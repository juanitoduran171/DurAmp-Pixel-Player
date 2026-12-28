//! La ventana: une la lista, el audio y el dibujo, y atiende ratón, teclado y menús.

use crate::analyzer::{self, Analyzer};
use crate::assoc;
use crate::audio::{Audio, Event};
use crate::browse::{self, count, Group, Page, Row, View};
use crate::eq::{EqSettings, BANDS, FREQS, PRESETS};
use crate::library::{Ids, Kind, Library, Personal};
use crate::lyrics::{self, Found};
use crate::media::{self, Media};
use crate::panel::Panel;
use crate::queue::{norm, Item, Queue, Rng, Sort};
use crate::skin::{Sheet, Skin, BUNDLED};
use crate::store::{self, Settings};
use crate::taskbar::{self, Taskbar};
use crate::tags::{self, Tags};
use crate::text::{blend, Target, Text};
use crate::tr;
use crate::view::{self, Hit, Layout, Middle, Mode, Scene, PANEL, STRIP, W};
use crate::vis::{self, Vis};
use crate::win::{popup, Menu};
use std::collections::HashSet;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Icon, Window, WindowId, WindowLevel};

const ROW: i32 = 14; // alto de cada fila, en px del skin
const DOUBLE_CLICK: Duration = Duration::from_millis(400);
const MIN_LIST: i32 = 116;
/// Al abrir varias canciones, Windows abre un DurAmp por cada una: se juntan en una sola lista
const GATHER: Duration = Duration::from_millis(250);
/// Si alguna llega tarde, va a la misma lista. Es menos de lo que se tarda en abrir otra canción a mano: esa suena directo
const STRAGGLER: Duration = Duration::from_millis(600);
/// Mantener presionado el visualizador abre el analizador, como en Android
const LONG_PRESS: Duration = Duration::from_millis(600);
/// Al volver a la ventana se revisa la carpeta de música, si pasó este tiempo desde la última vez
const RESCAN: Duration = Duration::from_secs(60);

/// Lo que llega desde otros hilos.
pub enum Msg {
    Files { paths: Vec<PathBuf>, how: Add },
    /// Se abrió DurAmp otra vez, con estos archivos y en este momento
    Open(Vec<PathBuf>, Instant),
    Tags(Vec<(u64, Option<Tags>)>),
    Skin(PathBuf),
    /// Eligió esta carpeta de música
    Root(PathBuf),
    /// Archivos leídos y total
    Scanning(usize, usize),
    /// None = sin cambios, o la carpeta no está disponible
    Scanned(Option<Box<Library>>),
    Key(media::Key),
    /// Windows quiere la imagen de la barra de tareas
    Preview(taskbar::Ask),
    /// Letra y carátula de la canción con este uid
    Found(u64, Box<Found>),
    /// Dónde guardar el preset del analizador
    SavePreset(PathBuf),
}

/// Lo que hay en la franja de abajo.
#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Heart,
    View(View),
    More,
    Ab,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Add {
    /// Reemplaza la lista y suena
    Play,
    /// Al final; suena solo si la lista estaba vacía
    Append,
}

#[derive(Clone)]
enum Cmd {
    OpenFiles(Add),
    OpenFolder(Add),
    Scale(u32),
    OnTop,
    Preview(u8),
    Skin(String),
    ImportSkin,
    /// Integrar (o quitar) estas extensiones en Windows
    Types(Vec<&'static str>, bool),
    DefaultApps,
    About,
    Quit,
    RemoveSelected,
    RemoveCurrent,
    KeepCurrent,
    Clear,
    ShowCurrent,
    SelectAll,
    SelectNone,
    Sort(Sort),
    Preset(usize),
    PlayRow(usize),
    PlayNext,
    Reveal(PathBuf),
    PickRoot,
    Rescan,
    Lyrics,
    Analyzer(analyzer::Cmd),
    View(View),
    PlayTracks { ids: Ids, start: usize, shuffle: bool },
    Enqueue { ids: Ids, next: bool },
    Favorite(PathBuf),
    /// Abre este artista en su pestaña
    Artist(String),
}

/// Valores de `set.preview`; cualquier otro es la ventana tal cual
const COVER: u8 = 0;
const VISUALIZER: u8 = 1;

type Surface = softbuffer::Surface<Rc<Window>, Rc<Window>>;

pub struct App {
    proxy: EventLoopProxy<Msg>,
    /// Archivos con los que se abrió, todavía llegando
    incoming: Vec<PathBuf>,
    incoming_at: Instant,
    /// Cuándo llegó el último, y si sigue a los que ya se abrieron
    arrived: Option<Instant>,
    late: bool,
    window: Option<Rc<Window>>,
    surface: Option<Surface>,
    set: Settings,
    scale: i32,
    base: Rc<Skin>,
    skin: Rc<Skin>,
    eq: Arc<EqSettings>,
    audio: Audio,
    queue: Queue,
    mode: Mode,
    scan: Sender<Vec<(u64, PathBuf)>>,

    vis: Vis,
    text: Text,
    canvas: Sheet,
    rows_dirty: bool,
    status: Option<(String, Instant)>,
    marquee: i32,
    marquee_at: Instant,
    next_tick: Instant,
    start: Instant,
    totals: String,

    mouse: (f32, f32), // en px del skin
    mods: ModifiersState,
    focused: bool,
    minimized: bool,
    pressed: Option<Hit>,
    seek: Option<f32>,
    last_click: Option<(Hit, usize, Instant)>,
    scroll: usize,
    selected: HashSet<u64>,
    anchor: usize,
    dropped: Vec<PathBuf>,
    exit: bool,

    lib: Arc<Library>,
    me: Personal,
    view: View,
    group: Option<Group>,
    group_scroll: usize,
    query: String,
    page: Page,
    /// Filas seleccionadas de `page`
    marked: HashSet<usize>,
    /// Zonas de la franja de pestañas, en px de la ventana
    strip: Vec<(i32, i32, Tab)>,
    scanning: Option<(usize, usize)>,
    next_root: Option<PathBuf>,
    scanned_at: Instant,
    navigated: Instant,
    /// Movió la lista a mano y dejó la canción actual fuera de la vista: no se le mueve
    away: bool,
    media: Option<Media>,
    taskbar: Option<Taskbar>,
    /// Visualizador de la barra de tareas, aparte del de la ventana, y cuándo lo pidió Windows por última vez
    mini: Vis,
    mini_at: Option<Instant>,
    media_seen: Option<(u64, Mode, u64)>,

    panel: Panel,
    /// Repetición A-B: canción, inicio y, si ya se marcó, final (ms)
    ab: Option<(u64, u64, Option<u64>)>,
    finder: Sender<(u64, PathBuf)>,
    drawn_at: Instant,
    ana: Analyzer,
    /// No se guarda: al volver a abrir la app se ve la carátula y letra
    ana_open: bool,
    pressed_at: Instant,
    mouse_inside: bool,
}

impl App {
    pub fn new(proxy: EventLoopProxy<Msg>, args: Vec<PathBuf>) -> App {
        let (set, items) = store::load();
        let eq = Arc::new(EqSettings::default());
        for i in 0..BANDS {
            eq.set_gain(i, set.gains[i]);
        }
        eq.set_preamp(set.preamp);
        eq.set_balance(set.balance);
        eq.set_enabled(set.eq_on);
        let audio = Audio::new(eq.clone());
        audio.set_volume(set.volume);
        let base = Skin::bundled(0);
        let now = Instant::now();
        let mut app = App {
            scan: start_scanner(proxy.clone()),
            finder: start_finder(proxy.clone()),
            panel: Panel::default(),
            ab: None,
            drawn_at: now,
            ana: Analyzer::new(&set.phases),
            ana_open: false,
            pressed_at: now,
            mouse_inside: false,
            proxy,
            arrived: (!args.is_empty()).then_some(now),
            incoming: args,
            incoming_at: now,
            late: false,
            window: None,
            surface: None,
            scale: 2,
            skin: base.clone(),
            base,
            eq,
            audio,
            queue: Queue::default(),
            mode: Mode::Stop,
            vis: Vis::new(),
            text: Text::default(),
            canvas: Sheet::new(0, 0),
            rows_dirty: true,
            status: None,
            marquee: 0,
            marquee_at: now,
            next_tick: now,
            start: now,
            totals: String::new(),
            mouse: (-1.0, -1.0),
            mods: ModifiersState::empty(),
            focused: true,
            minimized: false,
            pressed: None,
            seek: None,
            last_click: None,
            scroll: 0,
            selected: HashSet::new(),
            anchor: 0,
            dropped: Vec::new(),
            exit: false,
            lib: Arc::new(Library::load()),
            me: Personal::load(),
            view: View::from_index(set.tab),
            group: None,
            group_scroll: 0,
            query: String::new(),
            page: Page::default(),
            marked: HashSet::new(),
            strip: Vec::new(),
            scanning: None,
            next_root: None,
            scanned_at: now,
            navigated: now - DOUBLE_CLICK,
            away: false,
            media: None,
            taskbar: None,
            mini: Vis::new(),
            mini_at: None,
            media_seen: None,
            set,
        };
        app.set.volume = app.set.volume.clamp(0.0, 1.0);
        app.set.list_h = app.set.list_h.max(MIN_LIST);
        if let Some(s) = app.find_skin(&app.set.skin) {
            app.skin = s;
        }
        app.queue.repeat = app.set.repeat;
        app.add_items(items, false);
        app.queue.cur = app.set.current.filter(|&c| c < app.queue.items.len());
        app.queue.set_shuffle(app.set.shuffle);
        app.rebuild();
        app
    }

    // ------------------------------------------------------------ reproducción

    fn play_at(&mut self, i: usize, at_ms: u64, playing: bool) {
        self.queue.cur = Some(i);
        let it = &self.queue.items[i];
        self.audio.load(it.uid, &it.path, at_ms);
        if playing {
            self.me.played(&it.path);
        }
        self.audio.set_playing(playing);
        self.mode = if playing { Mode::Play } else { Mode::Pause };
        self.marquee = 0;
        self.follow();
        self.queue_changed();
    }

    /// El usuario eligió esta fila.
    fn choose(&mut self, i: usize) {
        self.queue.items[i].failed = false;
        self.away = false;
        self.queue.select(i);
        self.play_at(i, 0, true);
    }

    fn stop(&mut self) {
        self.audio.stop();
        self.mode = Mode::Stop;
        self.rows_dirty = true;
    }

    /// Pasa a la siguiente por sí solo; al final de la lista se detiene.
    fn advance(&mut self) {
        match self.queue.next() {
            Some(n) => self.play_at(n, 0, true),
            None => self.stop(),
        }
    }

    /// La lista, el orden o la canción cambiaron: hay que recalcular lo que depende de ellos.
    fn queue_changed(&mut self) {
        if let Some(cur) = self.queue.current().map(|i| i.uid) {
            let next = self.queue.next().map(|n| (self.queue.items[n].uid, self.queue.items[n].path.clone()));
            self.audio.set_next(cur, next);
        }
        let total: u64 = self.queue.items.iter().map(|i| i.duration_ms).sum();
        let unknown = self.queue.items.iter().any(|i| i.duration_ms == 0);
        let cur = self.queue.current().map_or(0, |i| i.duration_ms);
        self.totals = if self.queue.items.is_empty() {
            String::new()
        } else {
            format!("{}/{}{}", if cur > 0 { clock(cur) } else { String::new() }, clock(total), if unknown { "+" } else { "" })
        };
        self.rows_dirty = true;
        self.scroll = self.scroll.min(self.max_scroll());
    }

    fn duration(&self) -> u64 {
        self.audio.info().and_then(|i| i.duration_ms).or(self.queue.current().map(|i| i.duration_ms)).unwrap_or(0)
    }

    fn seek_to(&mut self, ms: u64) {
        if let (Some(i), true) = (self.queue.cur, self.mode != Mode::Stop) {
            let it = &self.queue.items[i];
            // Repitiendo A-B no se puede pasar de B
            let ms = match self.ab {
                Some((uid, a, Some(b))) if uid == it.uid && ms >= b => a,
                _ => ms,
            };
            self.audio.load(it.uid, &it.path, ms.min(self.duration().saturating_sub(200)));
            self.media_seen = None; // que Windows muestre la posición nueva
        }
    }

    /// Primera vez marca A, la segunda marca B y repite, la tercera lo quita.
    fn press_ab(&mut self) {
        let Some(uid) = self.queue.current().map(|i| i.uid).filter(|_| self.mode != Mode::Stop) else {
            self.say(tr("Primero reproduce una canción", "Play a song first").into());
            return;
        };
        let pos = self.audio.position_ms();
        match self.ab {
            Some((_, a, None)) if pos < a + 500 => self.say(tr("A-B: el final debe ir después de A", "A-B: end must be after A").into()),
            Some((_, a, None)) => {
                self.ab = Some((uid, a, Some(pos)));
                self.audio.set_ab(Some((uid, a, pos)));
                self.seek_to(a);
                self.say(format!("A-B: {} {} {}", clock(a), tr("a", "to"), clock(pos)));
            }
            Some(_) => {
                self.clear_ab();
                // En el búfer ya había otra vuelta: se sigue desde aquí
                self.seek_to(pos);
                self.say(tr("A-B: borrado", "A-B: cleared").into());
            }
            None => {
                self.ab = Some((uid, pos, None));
                self.say(format!("{} {}", tr("A-B: inicio", "A-B: start"), clock(pos)));
            }
        }
        self.rows_dirty = true;
    }

    fn clear_ab(&mut self) {
        self.ab = None;
        self.audio.set_ab(None);
        self.rows_dirty = true;
    }

    fn seek_by(&mut self, delta: i64) {
        self.seek_to(self.audio.position_ms().saturating_add_signed(delta));
    }

    fn audio_events(&mut self) {
        for e in self.audio.events() {
            match e {
                Event::Started(id) => match self.queue.index_of(id) {
                    Some(i) if !self.queue.items[i].failed => {
                        self.queue.cur = Some(i);
                        self.me.played(&self.queue.items[i].path);
                        self.marquee = 0;
                        self.follow();
                        self.queue_changed();
                    }
                    Some(i) => {
                        self.queue.cur = Some(i);
                        self.advance();
                    }
                    None => self.advance(), // se quitó de la lista cuando ya estaba por sonar
                },
                Event::Failed(id, why) => {
                    if let Some(i) = self.queue.index_of(id) {
                        self.queue.items[i].failed = true;
                        let title = self.queue.items[i].title.clone();
                        self.say(format!("{title}: {why}"));
                    }
                    if self.queue.current().is_some_and(|c| c.uid == id) && self.mode != Mode::Stop {
                        if self.mode == Mode::Play { self.advance() } else { self.stop() }
                    } else {
                        self.queue_changed();
                    }
                }
                Event::Ended => self.advance(),
            }
        }
    }

    fn add_items(&mut self, items: Vec<Item>, next: bool) -> usize {
        let at = self.queue.add(items, next);
        let todo: Vec<_> = self.queue.items.iter().filter(|i| !i.scanned).map(|i| (i.uid, i.path.clone())).collect();
        if !todo.is_empty() {
            let _ = self.scan.send(todo);
        }
        self.queue_changed();
        at
    }

    /// Busca la música en otro hilo: una carpeta grande o un disco lento no congelan la ventana.
    fn add_paths(&self, paths: Vec<PathBuf>, how: Add) {
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let paths = tags::collect(paths);
            let _ = proxy.send_event(Msg::Files { paths, how });
        });
    }

    fn open_paths(&mut self, paths: Vec<PathBuf>, how: Add) {
        let (skins, music): (Vec<_>, Vec<_>) = paths.into_iter().partition(|p| tags::has_ext(p, &["wsz", "zip"]));
        if let Some(s) = skins.last() {
            self.import_skin(s);
        }
        if !music.is_empty() {
            self.add_paths(music, how);
        }
    }

    /// Abre lo que llegó de fuera cuando deja de llegar.
    fn open_incoming(&mut self) {
        if self.incoming.is_empty() || self.incoming_at.elapsed() < GATHER {
            return;
        }
        let paths = std::mem::take(&mut self.incoming);
        self.open_paths(paths, if self.late { Add::Append } else { Add::Play });
    }

    fn remove(&mut self, keep: impl Fn(&Item) -> bool) {
        let removed = self.queue.retain(|_, i| keep(i));
        self.selected.retain(|u| self.queue.items.iter().any(|i| i.uid == *u));
        if removed {
            match self.queue.cur {
                Some(c) if self.mode == Mode::Play => self.play_at(c, 0, true),
                _ => self.stop(),
            }
        }
        self.queue_changed();
        store::save_playlist(&self.queue.items);
    }

    fn save(&mut self) {
        let s = &mut self.set;
        s.gains = std::array::from_fn(|i| self.eq.gain(i));
        s.preamp = self.eq.preamp();
        s.balance = self.eq.balance();
        s.eq_on = self.eq.enabled();
        s.shuffle = self.queue.shuffle();
        s.repeat = self.queue.repeat;
        s.current = self.queue.cur;
        s.position_ms = if self.mode == Mode::Stop { 0 } else { self.audio.position_ms() };
        if let Some(p) = self.window.as_ref().filter(|_| !self.minimized).and_then(|w| w.outer_position().ok()) {
            s.window = Some((p.x, p.y));
        }
        store::save_settings(s);
        store::save_playlist(&self.queue.items);
    }

    // ------------------------------------------------------------ skins

    fn find_skin(&self, name: &str) -> Option<Rc<Skin>> {
        match BUNDLED.iter().position(|b| b.0 == name) {
            Some(0) => Some(self.base.clone()),
            Some(i) => Some(Skin::bundled(i)),
            None => Skin::load(&store::skins_dir().join(name), &self.base).ok().map(Rc::new),
        }
    }

    fn use_skin(&mut self, name: String) {
        if let Some(s) = self.find_skin(&name) {
            self.skin = s;
            self.panel.touch();
            self.set.skin = name;
            self.refresh_cover(); // la nota de "sin carátula" lleva sus colores
            self.rows_dirty = true;
        }
    }

    /// Revisa el archivo, lo copia a la carpeta de skins y lo usa.
    fn import_skin(&mut self, p: &Path) {
        let r = Skin::load(p, &self.base).and_then(|_| {
            let name = Path::new(p.file_name().unwrap_or_default()).with_extension("wsz");
            let to = store::skins_dir().join(&name);
            std::fs::create_dir_all(store::skins_dir()).map_err(|e| e.to_string())?;
            let same = p.canonicalize().ok().is_some_and(|a| to.canonicalize().ok() == Some(a));
            if !same {
                std::fs::copy(p, &to).map_err(|e| e.to_string())?;
            }
            Ok(name.to_string_lossy().into_owned())
        });
        match r {
            Ok(name) => self.use_skin(name),
            Err(e) => self.say(format!("{}: {e}", tr("Skin no válido", "Invalid skin"))),
        }
    }

    // ------------------------------------------------------------ menús

    fn menu(&mut self, m: Vec<Menu<Cmd>>) {
        let Some(hwnd) = self.hwnd() else { return };
        self.pressed = None;
        self.redraw();
        if let Some(c) = popup(hwnd, &m) {
            self.run(c);
        }
    }

    fn main_menu(&mut self) {
        let mut skins: Vec<String> = BUNDLED.iter().map(|b| b.0.to_string()).collect();
        if let Ok(d) = std::fs::read_dir(store::skins_dir()) {
            let mut own: Vec<_> = d.flatten().map(|e| e.path()).filter(|p| tags::has_ext(p, &["wsz"])).collect();
            own.sort();
            skins.extend(own.iter().filter_map(|p| Some(p.file_name()?.to_string_lossy().into_owned())));
        }
        let mut sk: Vec<Menu<Cmd>> = skins
            .into_iter()
            .map(|n| Menu::Check(n.trim_end_matches(".wsz").into(), n == self.set.skin, Cmd::Skin(n)))
            .collect();
        sk.extend([Menu::Sep, Menu::Item(tr("Importar…", "Import…").into(), Cmd::ImportSkin)]);
        let sizes = (1..=self.max_scale()).map(|n| Menu::Check(format!("{n}×"), n as i32 == self.scale, Cmd::Scale(n))).collect();
        let on: Vec<bool> = assoc::TYPES.iter().map(|t| assoc::is_on(t)).collect();
        let mut types: Vec<Menu<Cmd>> = assoc::TYPES
            .iter()
            .zip(&on)
            .map(|(t, on)| {
                let name = if *t == "wsz" { "WSZ (skins)".into() } else { t.to_uppercase() };
                Menu::Check(name, *on, Cmd::Types(vec![t], !on))
            })
            .collect();
        types.push(Menu::Sep);
        types.push(Menu::Item(tr("Todos", "All").into(), Cmd::Types(assoc::TYPES.to_vec(), true)));
        types.push(Menu::Item(tr("Ninguno", "None").into(), Cmd::Types(assoc::TYPES.to_vec(), false)));
        if on.contains(&true) {
            types.push(Menu::Sep);
            types.push(Menu::Item(tr("Elegir como predeterminado…", "Set as default…").into(), Cmd::DefaultApps));
        }
        let preview = [tr("Carátula", "Album cover"), tr("Visualizador", "Visualizer"), tr("Ventana", "Window")];
        let preview = (0..).zip(preview).map(|(i, n)| Menu::Check(n.into(), i == self.set.preview, Cmd::Preview(i))).collect();
        self.menu(vec![
            Menu::Item(tr("Abrir archivos…\tL", "Open files…\tL").into(), Cmd::OpenFiles(Add::Play)),
            Menu::Item(tr("Abrir carpeta…\tMayús+L", "Open folder…\tShift+L").into(), Cmd::OpenFolder(Add::Play)),
            Menu::Sep,
            Menu::Item(tr("Carpeta de música…", "Music folder…").into(), Cmd::PickRoot),
            Menu::Item(tr("Actualizar biblioteca", "Update library").into(), Cmd::Rescan),
            Menu::Sep,
            Menu::Check(tr("Carátula y letra\tK", "Cover and lyrics\tK").into(), self.layout().middle == Middle::Lyrics, Cmd::Lyrics),
            Menu::Check(tr("Analizador\tN", "Analyzer\tN").into(), self.layout().middle == Middle::Analyzer, Cmd::Analyzer(analyzer::Cmd::Close)),
            Menu::Sub("Skins".into(), sk),
            Menu::Sub(tr("Tamaño", "Size").into(), sizes),
            Menu::Check(tr("Siempre visible", "Always on top").into(), self.set.on_top, Cmd::OnTop),
            Menu::Sub(tr("Vista previa en la barra", "Taskbar preview").into(), preview),
            Menu::Sep,
            Menu::Sub(tr("Tipos de archivo", "File types").into(), types),
            Menu::Item(tr("Acerca de…", "About…").into(), Cmd::About),
            Menu::Item(tr("Salir", "Exit").into(), Cmd::Quit),
        ]);
    }

    fn row_menu(&mut self, i: usize) {
        let it = &self.queue.items[i];
        let mut m = vec![
            Menu::Item(tr("Reproducir", "Play").into(), Cmd::PlayRow(i)),
            Menu::Item(tr("Reproducir a continuación", "Play next").into(), Cmd::PlayNext),
            Menu::Item(tr("Quitar de la lista\tSupr", "Remove from the list\tDel").into(), Cmd::RemoveSelected),
            Menu::Sep,
        ];
        m.extend(self.song_menu(it.path.clone(), &it.artist));
        self.menu(m);
    }

    /// Lo que se puede hacer con una canción, esté en la lista o en la biblioteca.
    fn song_menu(&self, path: PathBuf, artist: &str) -> Vec<Menu<Cmd>> {
        let fav = if self.me.is_favorite(&path) { tr("Quitar de favoritos", "Remove from favorites") } else { tr("Agregar a favoritos", "Add to favorites") };
        let mut m = vec![Menu::Item(fav.into(), Cmd::Favorite(path.clone()))];
        if !artist.is_empty() && self.lib.find(&path).is_some() {
            m.push(Menu::Item(format!("{} {artist}", tr("Más de", "More from")), Cmd::Artist(artist.into())));
        }
        m.push(Menu::Item(tr("Mostrar en la carpeta", "Show in folder").into(), Cmd::Reveal(path)));
        m
    }

    fn library_menu(&mut self, i: usize) {
        let ids = self.marked_tracks();
        if ids.is_empty() {
            return;
        }
        let mut m = vec![
            Menu::Item(tr("Reproducir", "Play").into(), Cmd::PlayTracks { ids: ids.clone(), start: 0, shuffle: false }),
            Menu::Item(tr("Aleatorio", "Shuffle").into(), Cmd::PlayTracks { ids: ids.clone(), start: Rng::default().below(ids.len()), shuffle: true }),
            Menu::Item(tr("Reproducir a continuación", "Play next").into(), Cmd::Enqueue { ids: ids.clone(), next: true }),
            Menu::Item(tr("Añadir a la lista", "Add to playlist").into(), Cmd::Enqueue { ids, next: false }),
        ];
        if let Row::Track(t) = self.page.rows[i] {
            let t = &self.lib.tracks[t as usize];
            m.push(Menu::Sep);
            m.extend(self.song_menu(t.path.clone(), t.artist()));
        }
        self.menu(m);
    }

    // ------------------------------------------------------------ biblioteca

    /// Abre una pestaña desde el principio.
    fn show(&mut self, v: View) {
        self.view = v;
        self.away = false;
        self.group = None;
        self.scroll = 0;
        self.anchor = 0;
        self.navigated = Instant::now();
        if v != View::Search {
            self.set.tab = v as u8;
        }
        if !self.set.show_list {
            self.set.show_list = true;
            self.resize();
        }
        self.rebuild();
        self.follow();
    }

    /// Vuelve a armar las filas de la biblioteca.
    fn rebuild(&mut self) {
        self.marked.clear();
        self.page = match self.scanning {
            _ if self.view == View::Queue => Page::default(),
            Some((n, total)) if self.lib.tracks.is_empty() => {
                Page { head: format!("{} {n}/{total}", tr("Leyendo la música…", "Reading your music…")), rows: vec![] }
            }
            _ => Page::build(&self.lib, &self.me, self.view, self.group.as_ref(), &self.query),
        };
        self.scroll = self.scroll.min(self.max_scroll());
        self.rows_dirty = true;
    }

    fn open_group(&mut self, g: Group) {
        self.group_scroll = self.scroll;
        self.group = Some(g);
        self.scroll = 0;
        self.anchor = 0;
        self.navigated = Instant::now();
        self.rebuild();
    }

    fn close_group(&mut self) {
        if self.group.take().is_some() {
            self.navigated = Instant::now();
            self.rebuild();
            self.scroll = self.group_scroll.min(self.max_scroll());
        }
    }

    fn set_query(&mut self, q: String) {
        self.query = q;
        self.group = None;
        self.scroll = 0;
        self.anchor = 0;
        self.rebuild();
    }

    /// Canciones de las filas seleccionadas, en orden; un grupo cuenta por todas las suyas.
    fn marked_tracks(&self) -> Ids {
        let mut rows: Vec<usize> = self.marked.iter().copied().collect();
        rows.sort();
        let mut out = Ids::new();
        for i in rows {
            match self.page.rows.get(i) {
                Some(Row::Track(t)) => out.push(*t),
                Some(Row::Group { tracks, .. }) => out.extend(tracks),
                _ => {}
            }
        }
        out
    }

    /// Clic en una acción o un grupo; en una canción, doble clic o Entre.
    fn activate(&mut self, i: usize) {
        match self.page.rows.get(i).cloned() {
            Some(Row::PlayAll) => self.play_tracks(self.page.tracks(), 0, false),
            Some(Row::ShuffleAll) => {
                let ids = self.page.tracks();
                let start = Rng::default().below(ids.len());
                self.play_tracks(ids, start, true);
            }
            Some(Row::PickFolder(_)) => self.run(Cmd::PickRoot),
            Some(Row::Group { title, tracks, .. }) => self.open_group(Group { title, tracks }),
            Some(Row::Track(_)) => {
                let start = self.page.rows[..i].iter().filter(|r| matches!(r, Row::Track(_))).count();
                self.play_tracks(self.page.tracks(), start, false);
            }
            _ => {}
        }
    }

    /// Reemplaza la lista de reproducción por estas canciones.
    fn play_tracks(&mut self, ids: Ids, start: usize, shuffle: bool) {
        if ids.is_empty() {
            return;
        }
        let shuffle = shuffle || self.queue.shuffle();
        self.away = false;
        self.stop();
        self.queue.clear();
        self.selected.clear();
        self.queue.set_shuffle(false);
        self.add_items(ids.iter().map(|&i| self.lib.tracks[i as usize].item()).collect(), false);
        self.queue.cur = Some(start);
        self.queue.set_shuffle(shuffle); // con la elegida de primera
        self.play_at(start, 0, true);
        store::save_playlist(&self.queue.items);
    }

    fn scan(&mut self, root: Option<PathBuf>) {
        let Some(root) = root.or_else(|| self.lib.root.clone()) else { return };
        if self.scanning.is_some() {
            self.next_root = Some(root);
            return;
        }
        self.scanning = Some((0, 0));
        let (old, proxy) = (self.lib.clone(), self.proxy.clone());
        std::thread::spawn(move || {
            let tell = Mutex::new(proxy.clone());
            let r = Library::scan(&root, &old, |n, total| {
                let _ = tell.lock().unwrap().send_event(Msg::Scanning(n, total));
            });
            let new = r.ok().flatten();
            if let Some(l) = &new {
                l.save();
            }
            let _ = proxy.send_event(Msg::Scanned(new.map(Box::new)));
        });
    }

    fn scanned(&mut self, new: Option<Box<Library>>) {
        self.scanning = None;
        self.scanned_at = Instant::now();
        if let Some(new) = new {
            let new = Arc::new(*new);
            // El grupo abierto se busca de nuevo: los índices cambiaron
            if let Some(g) = self.group.take() {
                let tracks = match self.view.kind() {
                    Some(k) => new.groups(k).into_iter().find(|x| norm(&x.0) == norm(&g.title)).map_or(vec![], |x| x.1),
                    None => new.resolve(g.tracks.iter().map(|&i| &self.lib.tracks[i as usize].path)),
                };
                self.group = (!tracks.is_empty()).then_some(Group { title: g.title, tracks });
            }
            if new.root != self.lib.root {
                self.say(format!("{}: {}", tr("Biblioteca", "Library"), count(new.tracks.len())));
            }
            self.lib = new;
        }
        self.rebuild();
        if let Some(r) = self.next_root.take() {
            self.scan(Some(r));
        }
    }

    fn heart(&mut self) {
        match self.queue.current().map(|i| i.path.clone()) {
            Some(p) => self.run(Cmd::Favorite(p)),
            None => self.say(tr("No hay ninguna canción sonando", "No song is playing").into()),
        }
    }

    fn press_strip(&mut self) {
        let x = (self.mouse.0 * self.scale as f32) as i32;
        let Some(&(.., t)) = self.strip.iter().find(|z| x >= z.0 && x < z.1) else { return };
        match t {
            Tab::Heart => self.heart(),
            Tab::Ab => self.press_ab(),
            Tab::View(v) => self.show(v),
            Tab::More => self.menu(browse::MORE.iter().map(|&v| Menu::Check(v.name().into(), v == self.view, Cmd::View(v))).collect()),
        }
    }

    /// Cuenta a Windows qué suena, solo cuando cambia.
    fn update_media(&mut self) {
        let Some(it) = self.queue.current() else { return };
        let now = (it.uid, self.mode, self.duration());
        if self.media_seen == Some(now) {
            return;
        }
        let at = self.audio.position_ms();
        if let Some(m) = &mut self.media {
            m.show(&it.title, &it.artist, now.2);
            m.state((self.mode != Mode::Stop).then_some(self.mode == Mode::Play), at);
        }
        self.media_seen = Some(now);
    }

    fn update_taskbar(&self) {
        let Some(t) = &self.taskbar else { return };
        let song = self.queue.current();
        let favorite = song.is_some_and(|i| self.me.is_favorite(&i.path));
        let changed = t.show(taskbar::State { song: song.is_some(), playing: self.mode == Mode::Play, favorite });
        // Mientras se ve, Windows la vuelve a pedir cada vez; al dejar de pedirla, se para
        let watched = self.mini_at.is_some_and(|t| t.elapsed() < Duration::from_secs(1));
        if self.set.preview == VISUALIZER && (changed || watched) {
            t.refresh();
        }
    }

    fn apply_preview(&self) {
        if let Some(t) = &self.taskbar {
            t.set_custom(self.set.preview <= VISUALIZER);
        }
    }

    /// Windows pide la imagen; también con la ventana minimizada.
    fn preview(&mut self, ask: taskbar::Ask) {
        let image = match ask {
            taskbar::Ask::Key(k) => return self.media_key(k),
            taskbar::Ask::Thumb(w, h) if self.set.preview == VISUALIZER => {
                self.mini_at = Some(Instant::now());
                // Apagado en la ventana, aquí se pidió igual
                let mode = match vis::Mode::from_u8(self.set.vis) {
                    vis::Mode::Off => vis::Mode::Spectrum,
                    m => m,
                };
                let mut samples = [0.0; vis::N];
                let rate = if self.mode == Mode::Play { self.audio.read_tap(&mut samples) } else { None };
                self.mini.update(mode, rate.map(|_| &samples), rate.unwrap_or(44100), &self.skin.vis_colors);
                vis::enlarge(&self.mini.sheet, (w, h))
            }
            taskbar::Ask::Thumb(w, h) => self.panel.cover((w, h), &mut self.text, &self.skin),
            taskbar::Ask::Peek => {
                self.redraw();
                let size = self.size();
                let mut s = Sheet::new(size.width as usize, size.height as usize);
                self.compose(&mut s.px, s.w, s.h, (0, s.h));
                if let Some(t) = &self.taskbar {
                    t.peek(&s);
                }
                return;
            }
        };
        if let Some(t) = &self.taskbar {
            t.thumb(&image);
        }
    }

    /// Pide la carátula y la letra de la canción actual, si se van a ver.
    fn find_panel(&mut self) {
        if self.layout().middle != Middle::Lyrics && self.set.preview != COVER {
            return;
        }
        let it = self.queue.current();
        if self.panel.song != it.map(|i| i.uid) {
            let had = self.panel.has_cover();
            self.panel.set_song(it.map(|i| i.uid));
            if let Some(i) = it {
                let _ = self.finder.send((i.uid, i.path.clone()));
            } else if had {
                self.refresh_cover();
            }
        }
    }

    fn refresh_cover(&self) {
        if let Some(t) = self.taskbar.as_ref().filter(|_| self.set.preview == COVER) {
            t.refresh();
        }
    }

    fn media_key(&mut self, k: media::Key) {
        match k {
            media::Key::Play if self.mode != Mode::Play => self.act(Hit::Play),
            media::Key::Pause if self.mode == Mode::Play => self.toggle_pause(),
            media::Key::Toggle => self.act(if self.mode == Mode::Stop { Hit::Play } else { Hit::Pause }),
            media::Key::Stop => self.stop(),
            media::Key::Next => self.act(Hit::Next),
            media::Key::Prev => self.act(Hit::Prev),
            media::Key::SeekBy(d) => self.seek_by(d),
            media::Key::SeekTo(p) => self.seek_to(p),
            media::Key::Favorite => self.heart(),
            _ => {}
        }
    }

    /// Los cuadros de diálogo van en otro hilo: la música y el visualizador no se detienen.
    fn dialog(&self, f: impl FnOnce(rfd::FileDialog) -> Option<Msg> + Send + 'static) {
        let mut d = rfd::FileDialog::new();
        if let Some(w) = &self.window {
            d = d.set_parent(w);
        }
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            if let Some(m) = f(d) {
                let _ = proxy.send_event(m);
            }
        });
    }

    fn run(&mut self, c: Cmd) {
        match c {
            Cmd::OpenFiles(how) => self.dialog(move |d| {
                let paths = d.add_filter(tr("Música", "Music"), &tags::AUDIO).pick_files()?;
                Some(Msg::Files { paths, how })
            }),
            Cmd::OpenFolder(how) => self.dialog(move |d| Some(Msg::Files { paths: tags::collect(vec![d.pick_folder()?]), how })),
            Cmd::ImportSkin => self.dialog(|d| Some(Msg::Skin(d.add_filter("Skins (.wsz)", &["wsz", "zip"]).pick_file()?))),
            Cmd::Scale(n) => {
                self.set.scale = n;
                self.scale = n as i32;
                self.resize();
            }
            Cmd::OnTop => {
                self.set.on_top = !self.set.on_top;
                self.apply_on_top();
            }
            Cmd::Preview(n) => {
                self.set.preview = n;
                self.apply_preview();
            }
            Cmd::Skin(n) => self.use_skin(n),
            Cmd::Types(t, on) => {
                let ok = if on { assoc::change(&t, &[]) } else { assoc::change(&[], &t) };
                let what = if let [one] = t[..] { one.to_uppercase() } else { tr("Todos los tipos", "All types").into() };
                self.say(match (ok, on) {
                    (false, _) => tr("Windows no dejó cambiar los tipos de archivo", "Windows did not allow changing file types").into(),
                    (_, true) => format!("{what}: {}", tr("integrado en Windows", "added to Windows")),
                    (_, false) => format!("{what}: {}", tr("quitado de Windows", "removed from Windows")),
                });
            }
            Cmd::DefaultApps => crate::win::default_apps(),
            Cmd::About => {
                let text = format!(
                    "DurAmp Pixel Player {}{}\n\n{} Juanito Durán\ngithub.com/juanitoduran171/DurAmp-Pixel-Player\n\n{}\n\n{}\nCopyright (c) 2008-2015 Max Mikhailov, {}",
                    env!("CARGO_PKG_VERSION"),
                    if store::portable().is_some() { " portable" } else { "" },
                    tr("Hecho por", "Made by"),
                    tr("Licencia MIT (el logo no está incluido en la licencia).", "MIT License (the logo is not covered by the license)."),
                    tr("Analizador de espectro: port de Seven Phases Spectrum Analyzer 1.09.", "Spectrum analyzer: port of Seven Phases Spectrum Analyzer 1.09."),
                    tr("licencia MIT.", "MIT License.")
                );
                std::thread::spawn(move || rfd::MessageDialog::new().set_title("DurAmp").set_description(text).show());
            }
            Cmd::Quit => self.exit = true,
            Cmd::RemoveSelected => {
                let sel = self.selected.clone();
                self.remove(|i| !sel.contains(&i.uid));
            }
            Cmd::RemoveCurrent | Cmd::KeepCurrent => {
                let Some(cur) = self.queue.current().map(|i| i.uid) else { return };
                let keep = matches!(c, Cmd::KeepCurrent);
                self.remove(|i| (i.uid == cur) == keep);
            }
            Cmd::Clear => self.remove(|_| false),
            Cmd::ShowCurrent => {
                self.show(View::Queue);
                if let Some(c) = self.queue.cur {
                    self.scroll = c.saturating_sub(2).min(self.max_scroll());
                    self.rows_dirty = true;
                }
            }
            Cmd::SelectAll => {
                self.selected = self.queue.items.iter().map(|i| i.uid).collect();
                self.marked = (0..self.page.rows.len()).filter(|&i| matches!(self.page.rows[i], Row::Track(_))).collect();
                self.rows_dirty = true;
            }
            Cmd::SelectNone => {
                self.selected.clear();
                self.marked.clear();
                self.rows_dirty = true;
            }
            Cmd::Sort(by) => {
                self.queue.sort(by);
                self.queue_changed();
            }
            Cmd::Preset(p) => {
                for i in 0..BANDS {
                    self.eq.set_gain(i, PRESETS[p].2[i]);
                }
                self.eq.set_preamp(0.0);
                self.eq.set_enabled(true);
            }
            Cmd::PlayRow(i) => self.choose(i),
            Cmd::PlayNext => {
                // Se agregan otra vez justo después de la actual
                let items: Vec<Item> = self.queue.items.iter().filter(|i| self.selected.contains(&i.uid)).cloned().collect();
                self.add_items(items, true);
            }
            Cmd::PickRoot => self.dialog(|d| Some(Msg::Root(d.pick_folder()?))),
            Cmd::Rescan => self.scan(None),
            Cmd::Lyrics => self.toggle_lyrics(),
            Cmd::Analyzer(c) => self.analyzer_cmd(c),
            Cmd::View(v) => self.show(v),
            Cmd::PlayTracks { ids, start, shuffle } => self.play_tracks(ids, start, shuffle),
            Cmd::Enqueue { ids, next } => {
                let items = ids.iter().map(|&i| self.lib.tracks[i as usize].item()).collect();
                if self.queue.items.is_empty() {
                    self.play_tracks(ids, 0, false);
                } else {
                    self.add_items(items, next);
                    self.say(if next { tr("Sonará a continuación", "Playing next") } else { tr("Añadido a la lista", "Added to playlist") }.into());
                }
            }
            Cmd::Favorite(p) => {
                let on = self.me.toggle_favorite(&p);
                self.say(if on { tr("Agregada a favoritos", "Added to favorites") } else { tr("Quitada de favoritos", "Removed from favorites") }.into());
                if self.view == View::Favorites {
                    self.rebuild();
                }
                self.rows_dirty = true;
            }
            Cmd::Artist(name) => {
                self.show(View::Artists);
                let g = self.lib.groups(Kind::Artist).into_iter().enumerate().find(|g| norm(&g.1 .0) == norm(&name));
                if let Some((row, (title, tracks))) = g {
                    self.reveal_row(row);
                    self.open_group(Group { title, tracks });
                }
            }
            Cmd::Reveal(p) => {
                use std::os::windows::process::CommandExt;
                let _ = std::process::Command::new("explorer").raw_arg(format!("/select,\"{}\"", p.display())).spawn();
            }
        }
    }

    // ------------------------------------------------------------ ventana

    fn layout(&self) -> Layout {
        let middle = match () {
            _ if self.ana_open => Middle::Analyzer,
            _ if self.set.show_eq => Middle::Eq,
            _ if self.set.show_lyrics => Middle::Lyrics,
            _ => Middle::None,
        };
        Layout { middle, list: self.set.show_list.then_some(self.set.list_h) }
    }

    fn toggle_lyrics(&mut self) {
        self.set.show_lyrics = self.layout().middle != Middle::Lyrics;
        self.set.show_eq = false;
        self.ana_open = false;
        self.resize();
    }

    fn toggle_analyzer(&mut self) {
        self.ana_open = !self.ana_open;
        self.resize();
    }

    /// Como `update_panel`, para el analizador.
    fn update_analyzer(&mut self) -> (bool, bool) {
        let on = self.layout().middle == Middle::Analyzer;
        self.audio.set_analyzing(on);
        if !on {
            return (false, false);
        }
        let k = self.scale as f32;
        self.ana.feed(|v| self.audio.take_analyzed(v), self.mode == Mode::Play);
        let at = (self.mouse.0 * k, (self.mouse.1 - PANEL as f32) * k);
        let pointer = (self.mouse_inside && self.hit() == Some(Hit::Analyzer)).then_some(at);
        let changed = self.ana.render(&mut self.text, (W * self.scale) as usize, (PANEL * self.scale) as usize, pointer);
        (changed, changed)
    }

    fn analyzer_menu(&mut self) {
        let own = std::fs::read_dir(store::phases_dir()).into_iter().flatten().flatten().filter_map(|e| {
            let p = e.path();
            let v: crate::phases::Preset = store::read(p.to_str()?)?;
            Some((p.file_stem()?.to_string_lossy().into_owned(), p, std::array::from_fn(|i| crate::phases::clamp(i, v[i]))))
        });
        let menu = self.ana.menu(own.collect());
        let Some(hwnd) = self.hwnd() else { return };
        if let Some(c) = popup(hwnd, &menu) {
            self.run(Cmd::Analyzer(c));
        }
    }

    fn analyzer_cmd(&mut self, c: analyzer::Cmd) {
        use crate::phases::{COLORS, IN_PRESET};
        match c {
            analyzer::Cmd::Set(i, v) => self.ana.set(i, v),
            analyzer::Cmd::Load(p) => self.ana.load(&p),
            analyzer::Cmd::Color(i) => {
                let old = self.ana.s[i] as u32;
                if let Some(rgb) = self.hwnd().and_then(|h| crate::win::pick_color(h, old & 0xFFFFFF)) {
                    self.ana.set(i, (old & 0xFF000000 | rgb) as i32);
                }
            }
            analyzer::Cmd::DefaultColors => COLORS.iter().enumerate().for_each(|(i, &c)| self.ana.set(IN_PRESET + i, c as i32)),
            analyzer::Cmd::Save => {
                let _ = std::fs::create_dir_all(store::phases_dir());
                let name = tr("Mi preset", "My preset");
                self.dialog(move |d| {
                    let d = d.set_directory(store::phases_dir()).set_file_name(name).add_filter("Preset", &["json"]);
                    Some(Msg::SavePreset(d.save_file()?))
                });
            }
            analyzer::Cmd::Delete(p) => {
                let ok = std::fs::remove_file(&p).is_ok();
                let name = p.file_stem().unwrap_or_default().to_string_lossy();
                self.say(format!("{}: {name}", if ok { tr("Borrado", "Deleted") } else { tr("No se pudo borrar", "Could not delete") }));
            }
            analyzer::Cmd::Reset => self.ana.reset(),
            analyzer::Cmd::Freeze => self.ana.freeze(),
            analyzer::Cmd::Close => self.toggle_analyzer(),
        }
        self.set.phases = self.ana.s.to_vec();
    }

    /// Pide la letra si cambió la canción y mueve la que hay. Devuelve si hay que dibujarla y si sigue en movimiento.
    fn update_panel(&mut self) -> (bool, bool) {
        let dt = std::mem::replace(&mut self.drawn_at, Instant::now()).elapsed().as_secs_f32();
        if self.layout().middle != Middle::Lyrics {
            return (false, false);
        }
        self.find_panel();
        let it = self.queue.current();
        self.panel.set_names(it.map_or("DurAmp", |i| &i.title), it.map_or("", |i| &i.artist));
        let pos = (self.mode != Mode::Stop).then(|| self.audio.position_ms());
        self.panel.tick(&mut self.text, self.scale, view::lyrics_w(&self.skin), pos, dt.min(0.1))
    }

    fn max_scale(&self) -> u32 {
        let w = self.window.as_ref().and_then(|w| w.current_monitor()).map_or(1920, |m| m.size().width);
        (w / W as u32).clamp(1, 6)
    }

    fn size(&self) -> PhysicalSize<u32> {
        PhysicalSize::new((W * self.scale) as u32, (self.layout().height() * self.scale) as u32)
    }

    fn hwnd(&self) -> Option<isize> {
        match self.window.as_ref()?.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
            _ => None,
        }
    }

    /// Ajusta la ventana a lo que se ve. Si no cabe en la pantalla, sube; si aun así no cabe, la lista se acorta.
    fn resize(&mut self) {
        let (Some(win), Some((top, bottom))) = (self.window.clone(), self.hwnd().and_then(crate::win::work_area)) else { return };
        let over = self.layout().height() - (bottom - top) / self.scale;
        if over > 0 && self.set.show_list {
            self.set.list_h = (self.set.list_h - over).max(MIN_LIST);
        }
        self.scroll = self.scroll.min(self.max_scroll());
        self.rows_dirty = true;
        let size = self.size();
        let _ = win.request_inner_size(size);
        if let Ok(p) = win.outer_position() {
            let y = p.y.min(bottom - size.height as i32).max(top.min(p.y));
            if y != p.y {
                win.set_outer_position(PhysicalPosition::new(p.x, y));
            }
        }
    }

    fn apply_on_top(&self) {
        if let Some(w) = &self.window {
            w.set_window_level(if self.set.on_top { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal });
        }
    }

    fn visible_rows(&self) -> usize {
        self.layout().rows().map_or(0, |r| ((r.3 - r.1 - self.header()) / ROW).max(0) as usize)
    }

    /// Alto del encabezado de la biblioteca; la lista de reproducción no lleva.
    fn header(&self) -> i32 {
        if self.view == View::Queue { 0 } else { ROW + 2 }
    }

    fn row_count(&self) -> usize {
        if self.view == View::Queue { self.queue.items.len() } else { self.page.rows.len() }
    }

    fn max_scroll(&self) -> usize {
        self.row_count().saturating_sub(self.visible_rows())
    }

    /// Mantiene a la vista la canción que suena.
    fn follow(&mut self) {
        if let (Some(c), View::Queue, false) = (self.queue.cur, self.view, self.away) {
            self.reveal_row(c);
        }
    }

    fn reveal_row(&mut self, i: usize) {
        let n = self.visible_rows().max(1);
        if i < self.scroll {
            self.scroll = i;
        } else if i >= self.scroll + n {
            self.scroll = i + 1 - n;
        }
        self.rows_dirty = true;
    }

    fn check_away(&mut self) {
        let shown = self.scroll..self.scroll + self.visible_rows();
        self.away = self.view == View::Queue && self.queue.cur.is_some_and(|c| !shown.contains(&c));
    }

    fn scroll_by(&mut self, d: i32) {
        self.scroll = self.scroll.saturating_add_signed(d as isize).min(self.max_scroll());
        self.check_away();
        self.rows_dirty = true;
    }

    /// Texto temporal en el marcador, en lugar del título.
    fn say(&mut self, s: String) {
        self.status = Some((s, Instant::now() + Duration::from_millis(1500)));
    }

    fn title(&self) -> String {
        if let Some((s, _)) = &self.status {
            return s.clone();
        }
        match (self.queue.cur, self.queue.current()) {
            (Some(i), Some(it)) => {
                let d = self.duration();
                let time = if d > 0 { format!(" ({})", clock(d)) } else { String::new() };
                format!("{}. {}{time}", i + 1, it.label())
            }
            _ => "DurAmp".into(),
        }
    }

    // ------------------------------------------------------------ dibujo

    /// Dibuja solo si algo cambió. Devuelve si hay animación en curso.
    fn redraw(&mut self) -> bool {
        let now = Instant::now();
        if self.status.as_ref().is_some_and(|s| now >= s.1) {
            self.status = None;
            self.marquee = 0;
        }
        if now - self.marquee_at >= Duration::from_millis(220) {
            self.marquee_at = now;
            self.marquee += 5;
        }
        let vis_mode = vis::Mode::from_u8(self.set.vis);
        let mut samples = [0.0; vis::N];
        let rate = if self.mode == Mode::Play && vis_mode != vis::Mode::Off { self.audio.read_tap(&mut samples) } else { None };
        let shown = self.vis.update(vis_mode, rate.map(|_| &samples), rate.unwrap_or(44100), &self.skin.vis_colors);

        // Los dos se dibujan encima del lienzo, en el mismo lugar
        let (a, b) = (self.update_panel(), self.update_analyzer());
        let (panel_dirty, panel_moving) = (a.0 || b.0, a.1 || b.1);
        let layout = self.layout();
        let (title, dur) = (self.title(), self.duration());
        let max = self.max_scroll();
        let mut c = Sheet::new(W as usize, layout.height() as usize);
        view::draw(
            &mut c,
            &Scene {
                skin: &self.skin,
                layout,
                focused: self.focused,
                mode: self.mode,
                pos_ms: self.audio.position_ms(),
                dur_ms: dur,
                blink: self.mode == Mode::Pause && (self.start.elapsed().as_millis() / 500) % 2 == 1,
                remaining: self.set.remaining,
                title: &title,
                marquee: self.marquee,
                info: self.audio.info(),
                kbps: self.queue.current().map_or(0, |i| i.bitrate),
                volume: self.set.volume,
                eq: &self.eq,
                shuffle: self.queue.shuffle(),
                repeat: self.queue.repeat,
                pressed: self.pressed,
                ab: self.ab.filter(|_| dur > 0).map(|(_, a, b)| (a as f32 / dur as f32, b.map(|b| b as f32 / dur as f32))),
                seek: self.seek,
                vis: shown.then_some(&self.vis.sheet),
                totals: &self.totals,
                scroll: if max > 0 { self.scroll as f32 / max as f32 } else { 0.0 },
            },
        );
        // Filas del lienzo que cambiaron: casi siempre solo el visualizador, el título y la barra
        let old = &self.canvas;
        let changed = if self.rows_dirty || c.px.len() != old.px.len() {
            Some((0, c.h))
        } else {
            let mut diff = (0..c.h).filter(|y| c.px[y * c.w..(y + 1) * c.w] != old.px[y * c.w..(y + 1) * c.w]);
            diff.next().map(|a| (a, diff.next_back().unwrap_or(a) + 1))
        };
        // La letra va encima del lienzo: si se mueve o se toca su zona, se pinta entera
        let p = (PANEL as usize, 2 * PANEL as usize);
        let changed = match changed {
            None if panel_dirty => Some(p),
            Some(r) if panel_dirty || matches!(layout.middle, Middle::Lyrics | Middle::Analyzer) && r.0 < p.1 && r.1 > p.0 => Some((r.0.min(p.0), r.1.max(p.1))),
            r => r,
        };
        if let Some(range) = changed {
            self.canvas = c;
            self.rows_dirty = false;
            self.present(range);
        }
        shown || panel_moving || self.mode == Mode::Play && vis_mode != vis::Mode::Off
    }

    /// Pinta en la ventana las filas `range` del lienzo.
    fn present(&mut self, range: (usize, usize)) {
        let (Some(win), Some(mut surface)) = (self.window.clone(), self.surface.take()) else { return };
        let size = win.inner_size();
        if let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) {
            if surface.resize(w, h).is_ok() {
                if let Ok(mut buf) = surface.buffer_mut() {
                    let (w, h, k) = (size.width as usize, size.height as usize, self.scale as usize);
                    let list = self.layout().rows();
                    // Las filas de la lista llevan texto encima: si se tocan, se pinta todo
                    let whole = buf.age() == 0
                        || list.is_some_and(|l| range.0 < l.3 as usize && range.1 > l.1 as usize || range.1 > l.3 as usize + view::LIST_BOTTOM as usize);
                    let (y0, y1) = if whole { (0, h) } else { ((range.0 * k).min(h), (range.1 * k).min(h)) };
                    self.compose(&mut buf, w, h, (y0, y1));
                    if let Some(height) = NonZeroU32::new((y1 - y0) as u32) {
                        let rect = softbuffer::Rect { x: 0, y: y0 as u32, width: NonZeroU32::new(w as u32).unwrap(), height };
                        let _ = buf.present_with_damage(&[rect]);
                    }
                }
            }
        }
        self.surface = Some(surface);
    }

    /// Amplía el lienzo a la ventana (píxeles nítidos) y escribe las filas encima, a resolución real.
    fn compose(&mut self, out: &mut [u32], w: usize, h: usize, (y0, y1): (usize, usize)) {
        let (s, cw) = (self.scale as usize, self.canvas.w);
        for y in y0..y1 {
            let (cy, row) = (y / s, y * w);
            if cy >= self.canvas.h {
                out[row..row + w].fill(self.skin.normal_bg);
            } else if y % s != 0 {
                out.copy_within(row - w..row, row);
            } else {
                let src = &self.canvas.px[cy * cw..(cy + 1) * cw];
                for (o, c) in out[row..row + w].chunks_mut(s).zip(src) {
                    o.fill(*c);
                }
            }
        }
        let middle = self.layout().middle;
        if matches!(middle, Middle::Lyrics | Middle::Analyzer) && y0 <= PANEL as usize * s && y1 > PANEL as usize * s {
            let mut t = Target { px: out, w, clip: (0, y0 as i32, w as i32, y1 as i32) };
            if middle == Middle::Analyzer {
                self.ana.draw(&mut t, PANEL * self.scale);
            } else {
                self.panel.draw(&mut t, &mut self.text, &self.skin, PANEL);
            }
        }
        let Some(r) = self.layout().rows().filter(|_| (y0, y1) == (0, h)) else { return };
        let k = self.scale;
        let clip = (r.0 * k, (r.1 * k).min(h as i32), (r.2 * k).min(w as i32), (r.3 * k).min(h as i32));
        let mut t = Target { px: out, w, clip };
        let (size, pad) = (11.5 * k as f32, 3 * k);
        let skin = self.skin.clone();
        let dim = blend(skin.normal, skin.normal_bg, 100);
        if self.view == View::Queue && self.queue.items.is_empty() {
            let msg = tr("Arrastra aquí tu música, o pulsa ADD", "Drop your music here, or press ADD");
            let x = clip.0 as f32 + ((clip.2 - clip.0) as f32 - self.text.width(msg, size)) / 2.0;
            self.text.draw(&mut t, msg, x, (clip.1 + clip.3) / 2, size, dim);
        }
        let x0 = (clip.0 + pad) as f32;
        let x1 = (clip.2 - pad) as f32;
        let baseline = (10.4 * k as f32).round() as i32;
        if self.view != View::Queue {
            let mut right = x1;
            if self.view == View::Search && self.group.is_none() {
                right -= self.text.width(&self.page.head, size);
                let head = self.page.head.clone();
                self.text.draw(&mut t, &head, right, clip.1 + baseline, size, dim);
                let hint = if self.query.is_empty() { tr("Buscar…", "Search…") } else { "" };
                self.text.draw(&mut t, hint, x0 + pad as f32, clip.1 + baseline, size, dim);
                // Si no cabe, se ve el final, que es donde se escribe
                let mut q = self.query.as_str();
                while self.text.width(q, size) > right - x0 - 4.0 * pad as f32 {
                    q = &q[q.chars().next().map_or(0, char::len_utf8)..];
                }
                self.text.draw(&mut t, q, x0, clip.1 + baseline, size, skin.current);
                let caret = (x0 + self.text.width(q, size)).round() as i32 + k / 2;
                fill(&mut t, (caret, clip.1 + 2 * k, caret + (k / 2).max(1), clip.1 + 12 * k), skin.current);
            } else {
                let head = self.text.fit(&self.page.head, size, right - x0);
                self.text.draw(&mut t, &head, x0, clip.1 + baseline, size, skin.current);
            }
            let y = clip.1 + (ROW + 1) * k;
            fill(&mut t, (clip.0, y - k / 2, clip.2, y), skin.selected_bg);
        }
        let top = clip.1 + self.header() * k;
        let playing = self.queue.current().map(|i| (i.uid, i.path.clone()));
        for i in self.scroll..self.row_count().min(self.scroll + self.visible_rows() + 1) {
            let y = top + (i - self.scroll) as i32 * ROW * k;
            let row = self.look(i, playing.as_ref());
            if row.selected {
                fill(&mut t, (clip.0, y, clip.2, y + ROW * k), skin.selected_bg);
            }
            let color = if row.strong { skin.current } else { skin.normal };
            let color = if row.faded { blend(color, skin.normal_bg, 140) } else { color };
            let base = y + baseline;
            let mut right = x1;
            if !row.right.is_empty() {
                right -= self.text.width(&row.right, size);
                self.text.draw(&mut t, &row.right, right, base, size, color);
                right -= 2.0 * pad as f32;
            }
            let main = self.text.fit(&row.main, size, right - x0);
            self.text.draw(&mut t, &main, x0, base, size, color);
            let x = x0 + self.text.width(&main, size) + 2.0 * pad as f32;
            if !row.detail.is_empty() && right - x > (20 * k) as f32 {
                let d = self.text.fit(&row.detail, size, right - x);
                self.text.draw(&mut t, &d, x, base, size, blend(color, skin.normal_bg, 100));
            }
        }
        self.compose_strip(&mut t, h);
    }

    /// Texto y estado de la fila `i` de la pestaña abierta.
    fn look(&self, i: usize, playing: Option<&(u64, PathBuf)>) -> Look {
        let time = |ms| if ms > 0 { clock(ms) } else { String::new() };
        if self.view == View::Queue {
            let it = &self.queue.items[i];
            return Look {
                main: format!("{}. {}", i + 1, it.label()),
                right: time(it.duration_ms),
                strong: playing.is_some_and(|p| p.0 == it.uid),
                selected: self.selected.contains(&it.uid),
                faded: it.failed,
                ..Look::default()
            };
        }
        let mut l = Look { selected: self.marked.contains(&i), ..Look::default() };
        match &self.page.rows[i] {
            Row::PlayAll => (l.main, l.strong) = (tr("▶  Reproducir todo", "▶  Play all").into(), true),
            Row::ShuffleAll => (l.main, l.strong) = (tr("🔀  Aleatorio", "🔀  Shuffle").into(), true),
            Row::PickFolder(s) => (l.main, l.strong) = (s.to_string(), true),
            Row::Note(s) => (l.main, l.faded) = (s.clone(), true),
            Row::Section(s) => (l.main, l.strong) = (s.clone(), true),
            Row::Group { title, detail, .. } => (l.main, l.right) = (title.clone(), format!("{detail}  ›")),
            Row::Track(t) => {
                let t = &self.lib.tracks[*t as usize];
                l.main = t.title.clone();
                l.detail = if self.view == View::Artists { t.album() } else { t.artist() }.to_string();
                l.right = time(t.duration_ms);
                l.strong = playing.is_some_and(|p| p.1 == t.path);
            }
        }
        l
    }

    /// Corazón, búsqueda y pestañas, repartidos en el ancho de la ventana.
    fn compose_strip(&mut self, t: &mut Target, h: usize) {
        let Some(list) = self.set.show_list.then_some(self.layout().list_y() + self.set.list_h) else { return };
        let k = self.scale;
        let (y0, y1) = ((list * k).min(h as i32), ((list + STRIP) * k).min(h as i32));
        t.clip = (0, y0, t.w as i32, y1);
        let fav = self.queue.current().is_some_and(|i| self.me.is_favorite(&i.path));
        let more = if browse::MORE.contains(&self.view) { self.view.name() } else { tr("Más", "More") };
        let mut tabs = vec![(Tab::Heart, if fav { "♥" } else { "♡" }.to_string()), (Tab::View(View::Search), "🔍".into())];
        tabs.extend(browse::TABS.iter().map(|&v| (Tab::View(v), v.name().to_string())));
        tabs.push((Tab::More, format!("{more} ▾")));
        let ab = self.ab.map(|ab| ab.2.is_some());
        tabs.push((Tab::Ab, ab.map_or("A/B", |b| if b { "A-B" } else { "A-…" }).into()));
        let mut size = 11.0 * k as f32;
        let min_pad = 2.0 * k as f32;
        let mut widths: Vec<f32>;
        loop {
            widths = tabs.iter().map(|x| self.text.width(&x.1, size)).collect();
            if widths.iter().sum::<f32>() + tabs.len() as f32 * 2.0 * min_pad <= t.w as f32 || size < 7.0 * k as f32 {
                break;
            }
            size -= 0.25 * k as f32;
        }
        let pad = ((t.w as f32 - widths.iter().sum::<f32>()) / (2.0 * tabs.len() as f32)).max(0.0);
        self.strip.clear();
        let (skin, mut x) = (self.skin.clone(), 0.0);
        for ((tab, label), w) in tabs.into_iter().zip(widths) {
            let end = x + w + 2.0 * pad;
            let on = match tab {
                Tab::Heart => fav,
                Tab::View(v) => v == self.view,
                Tab::More => browse::MORE.contains(&self.view),
                Tab::Ab => ab.is_some(),
            };
            if tab == Tab::Ab && ab != Some(true) {
                // Con solo A marcado, sin fondo: todavía no repite
            } else if on && tab != Tab::Heart {
                fill(t, (x as i32, y0, end as i32, y1), skin.selected_bg);
            }
            self.text.draw(t, &label, x + pad, y0 + (11.0 * k as f32) as i32, size, if on { skin.current } else { skin.normal });
            self.strip.push((x as i32, end as i32, tab));
            x = end;
        }
    }

    // ------------------------------------------------------------ ratón

    fn hit(&self) -> Option<Hit> {
        view::hit(self.layout(), self.mouse.0.floor() as i32, self.mouse.1.floor() as i32)
    }

    fn row_at(&self) -> Option<usize> {
        let r = self.layout().rows()?;
        let y = self.mouse.1 as i32 - r.1 - self.header();
        let i = self.scroll + (y.max(0) / ROW) as usize;
        (y >= 0 && i < self.row_count()).then_some(i)
    }

    fn press(&mut self) {
        let Some(h) = self.hit() else { return };
        let row = if h == Hit::Rows { self.row_at() } else { None };
        let now = Instant::now();
        let key = row.unwrap_or(usize::MAX);
        let double = self.last_click.is_some_and(|l| l.0 == h && l.1 == key && now - l.2 < DOUBLE_CLICK);
        self.last_click = (!double).then_some((h, key, now));
        match h {
            Hit::Analyzer if double => {
                self.ana.reset();
                return;
            }
            Hit::Drag | Hit::Analyzer => {
                if let Some(w) = &self.window {
                    let _ = w.drag_window();
                }
                return;
            }
            Hit::Pos if self.mode == Mode::Stop || self.duration() == 0 => return,
            Hit::Bal if double => {
                self.eq.set_balance(0.0);
                self.say(balance_text(0.0));
                return;
            }
            Hit::Slider(b) if double => {
                self.set_slider(b, 0.0);
                return;
            }
            // Sin tiempos no hay a dónde saltar: mueve la ventana, como el resto del panel
            Hit::Lyrics if !self.panel.synced() => {
                if let Some(w) = &self.window {
                    let _ = w.drag_window();
                }
                return;
            }
            Hit::Strip => {
                self.press_strip();
                return;
            }
            Hit::Rows if self.view != View::Queue => {
                self.press_library(row, double);
                return;
            }
            Hit::Rows => {
                match row {
                    Some(i) if double => self.choose(i),
                    Some(i) => self.select_row(i, self.mods.control_key(), self.mods.shift_key()),
                    None => self.selected.clear(),
                }
                self.rows_dirty = true;
                return;
            }
            _ => {}
        }
        self.pressed = Some(h);
        self.pressed_at = now;
        self.drag();
    }

    fn press_library(&mut self, row: Option<usize>, double: bool) {
        // El segundo clic de un doble clic que ya abrió algo no debe caer en la página nueva
        if self.navigated.elapsed() < DOUBLE_CLICK {
            return;
        }
        let in_header = self.layout().rows().is_some_and(|r| (self.mouse.1 as i32) < r.1 + self.header());
        match row {
            None if in_header => self.close_group(),
            None => self.marked.clear(),
            Some(i) => match self.page.rows[i] {
                Row::Note(_) | Row::Section(_) => {}
                Row::Track(_) if !double => self.select_row(i, self.mods.control_key(), self.mods.shift_key()),
                _ => self.activate(i),
            },
        }
        self.rows_dirty = true;
    }

    fn select_row(&mut self, i: usize, ctrl: bool, shift: bool) {
        self.rows_dirty = true;
        if self.view != View::Queue {
            if !ctrl {
                self.marked.clear();
            }
            if shift {
                let a = self.anchor.min(self.page.rows.len() - 1);
                self.marked.extend(a.min(i)..=a.max(i));
            } else {
                self.anchor = i;
                if !self.marked.insert(i) {
                    self.marked.remove(&i);
                }
            }
            return;
        }
        let uid = self.queue.items[i].uid;
        if shift {
            let a = self.anchor.min(self.queue.items.len() - 1);
            if !ctrl {
                self.selected.clear();
            }
            self.selected.extend(self.queue.items[a.min(i)..=a.max(i)].iter().map(|x| x.uid));
        } else {
            self.anchor = i;
            if !ctrl {
                self.selected.clear();
            }
            if !self.selected.insert(uid) {
                self.selected.remove(&uid);
            }
        }
        self.rows_dirty = true;
    }

    fn set_slider(&mut self, band: Option<usize>, db: f32) {
        let name = match band {
            None => {
                self.eq.set_preamp(db);
                "Preamp".to_string()
            }
            Some(b) => {
                self.eq.set_gain(b, db);
                let f = FREQS[b];
                if f >= 1000 { format!("EQ: {} kHz", f / 1000) } else { format!("EQ: {f} Hz") }
            }
        };
        self.say(format!("{name}: {}{db:.1} dB", if db > 0.0 { "+" } else { "" }));
    }

    fn set_volume(&mut self, v: f32) {
        self.set.volume = v.clamp(0.0, 1.0);
        self.audio.set_volume(self.set.volume);
        self.say(format!("{}: {}%", tr("Volumen", "Volume"), (self.set.volume * 100.0).round()));
    }

    /// Mueve el control que se tiene agarrado.
    fn drag(&mut self) {
        let (x, y) = self.mouse;
        let l = self.layout();
        match self.pressed {
            Some(Hit::Pos) => {
                let (f, d) = (view::pos_at(x), self.duration());
                self.seek = Some(f);
                self.say(format!("{}: {}/{} ({}%)", tr("Ir a", "Seek to"), clock((f as f64 * d as f64) as u64), clock(d), (f * 100.0).round()));
            }
            Some(Hit::Vol) => self.set_volume(view::vol_at(x)),
            Some(Hit::Bal) => {
                self.eq.set_balance(view::bal_at(x));
                self.say(balance_text(self.eq.balance()));
            }
            Some(Hit::Slider(b)) => self.set_slider(b, view::db_at(y - PANEL as f32)),
            Some(Hit::Scroll) => {
                let f = view::scroll_at(y - l.list_y() as f32, self.set.list_h);
                self.scroll = (f * self.max_scroll() as f32).round() as usize;
                self.check_away();
                self.rows_dirty = true;
            }
            Some(Hit::Resize) => {
                let mut h = y as i32 + 8 - l.list_y();
                // Sin pasar del borde inferior de la pantalla
                let bottom = self.hwnd().and_then(crate::win::work_area).map(|a| a.1);
                let top = self.window.as_ref().and_then(|w| w.outer_position().ok()).map(|p| p.y);
                if let (Some(b), Some(t)) = (bottom, top) {
                    h = h.min((b - t) / self.scale - l.list_y() - STRIP);
                }
                let h = h.max(MIN_LIST);
                if h != self.set.list_h {
                    self.set.list_h = h;
                    self.resize();
                }
            }
            _ => {}
        }
    }

    fn release(&mut self) {
        let Some(p) = self.pressed.take() else { return };
        match p {
            Hit::Pos => {
                if let Some(f) = self.seek.take() {
                    self.seek_to((f as f64 * self.duration() as f64) as u64);
                }
            }
            Hit::Vol | Hit::Bal | Hit::Slider(_) | Hit::Scroll | Hit::Resize => {}
            _ if self.hit() == Some(p) => self.act(p),
            _ => {}
        }
    }

    /// Acción de un botón, venga del ratón o del teclado.
    fn act(&mut self, h: Hit) {
        let item = |es, en, c| Menu::Item(tr(es, en).to_string(), c);
        match h {
            Hit::Eject => self.run(Cmd::OpenFiles(Add::Play)),
            Hit::Options | Hit::List => self.main_menu(),
            Hit::Minimize => {
                if let Some(w) = &self.window {
                    w.set_minimized(true);
                }
            }
            Hit::Close => self.exit = true,
            Hit::Eq | Hit::EqClose => {
                self.set.show_eq = self.layout().middle != Middle::Eq;
                self.ana_open = false;
                self.resize();
            }
            Hit::LyricsClose => self.toggle_lyrics(),
            Hit::Lyrics => {
                if let (Some(ms), true) = (self.panel.time_at(self.mouse.1 - PANEL as f32), self.mode != Mode::Stop) {
                    self.panel.follow();
                    self.seek_to(ms);
                }
            }
            Hit::Pl | Hit::PlClose => {
                self.set.show_list = !self.set.show_list;
                self.resize();
            }
            Hit::Time => self.set.remaining = !self.set.remaining,
            Hit::Vis => self.set.vis = vis::Mode::from_u8(self.set.vis).next() as u8,
            Hit::Play => match (self.mode, self.queue.cur) {
                _ if self.queue.items.is_empty() => self.run(Cmd::OpenFiles(Add::Play)),
                (Mode::Play, _) => self.seek_to(0),
                (Mode::Pause, _) => self.toggle_pause(),
                (Mode::Stop, c) => {
                    let i = c.unwrap_or(0);
                    self.queue.items[i].failed = false;
                    self.play_at(i, 0, true);
                }
            },
            Hit::Pause => self.toggle_pause(),
            Hit::Stop => self.stop(),
            Hit::Next | Hit::Prev => {
                let to = if h == Hit::Next { self.queue.next() } else { self.queue.prev() };
                match (to, self.mode) {
                    // Detenido: solo cambia cuál es la actual
                    (Some(i), Mode::Stop) => {
                        self.queue.cur = Some(i);
                        self.follow();
                        self.queue_changed();
                    }
                    (Some(i), m) => self.play_at(i, 0, m == Mode::Play),
                    (None, _) if h == Hit::Prev => self.seek_to(0),
                    _ => {}
                }
            }
            Hit::Shuffle => {
                self.queue.set_shuffle(!self.queue.shuffle());
                self.queue_changed();
            }
            Hit::Repeat => {
                self.queue.repeat = !self.queue.repeat;
                self.queue_changed();
            }
            Hit::EqOn => self.eq.set_enabled(!self.eq.enabled()),
            Hit::EqPresets => self.menu(PRESETS.iter().enumerate().map(|(i, p)| item(p.0, p.1, Cmd::Preset(i))).collect()),
            Hit::Add => {
                let mut m = vec![
                    item("Archivos…", "Files…", Cmd::OpenFiles(Add::Append)),
                    item("Una carpeta…", "A folder…", Cmd::OpenFolder(Add::Append)),
                ];
                let ids = self.marked_tracks();
                if !ids.is_empty() {
                    m.insert(0, item("Lo seleccionado", "The selection", Cmd::Enqueue { ids, next: false }));
                }
                if !self.lib.tracks.is_empty() {
                    let ids = (0..self.lib.tracks.len() as u32).collect();
                    m.push(item("Toda la biblioteca", "Whole library", Cmd::Enqueue { ids, next: false }));
                }
                self.menu(m)
            }
            Hit::Rem => self.menu(vec![
                item("Quitar las seleccionadas", "Remove selected", Cmd::RemoveSelected),
                item("Quitar la canción actual", "Remove the current song", Cmd::RemoveCurrent),
                item("Dejar solo la canción actual", "Keep only the current song", Cmd::KeepCurrent),
                Menu::Sep,
                item("Vaciar la lista", "Clear the playlist", Cmd::Clear),
            ]),
            Hit::Sel => self.menu(vec![
                item("Ir a la canción actual", "Go to the current song", Cmd::ShowCurrent),
                item("Seleccionar todo", "Select all", Cmd::SelectAll),
                item("No seleccionar nada", "Select none", Cmd::SelectNone),
            ]),
            Hit::Misc => self.menu(vec![
                item("Ordenar por título", "Sort by title", Cmd::Sort(Sort::Title)),
                item("Ordenar por artista", "Sort by artist", Cmd::Sort(Sort::Artist)),
                item("Ordenar por carpeta y archivo", "Sort by folder and file", Cmd::Sort(Sort::Path)),
                Menu::Sep,
                item("Invertir el orden", "Reverse the order", Cmd::Sort(Sort::Reverse)),
                item("Mezclar", "Randomize", Cmd::Sort(Sort::Random)),
            ]),
            _ => {}
        }
    }

    fn toggle_pause(&mut self) {
        match self.mode {
            Mode::Play => self.mode = Mode::Pause,
            Mode::Pause => self.mode = Mode::Play,
            Mode::Stop => return,
        }
        self.audio.set_playing(self.mode == Mode::Play);
    }

    // ------------------------------------------------------------ teclado

    /// En la búsqueda, lo que se escribe va a la búsqueda. Devuelve si la tecla ya se usó.
    fn type_query(&mut self, k: &Key, text: Option<&str>) -> bool {
        if self.view != View::Search || self.mods.control_key() && !self.mods.alt_key() {
            return false;
        }
        if let Key::Named(NamedKey::Backspace) = k {
            if self.group.is_some() {
                self.close_group();
            } else {
                let mut q = self.query.clone();
                q.pop();
                self.set_query(q);
            }
            return true;
        }
        match text.map(|t| t.chars().filter(|c| !c.is_control()).collect::<String>()) {
            Some(t) if !t.is_empty() => {
                self.set_query(format!("{}{t}", self.query));
                true
            }
            _ => false,
        }
    }

    fn key(&mut self, k: Key) {
        let (ctrl, shift) = (self.mods.control_key(), self.mods.shift_key());
        let page = self.visible_rows().max(2) as i32 - 1;
        match k.as_ref() {
            Key::Named(n) => match n {
                NamedKey::Space => self.act(if self.mode == Mode::Stop { Hit::Play } else { Hit::Pause }),
                NamedKey::ArrowLeft => self.seek_by(-5000),
                NamedKey::ArrowRight => self.seek_by(5000),
                NamedKey::ArrowUp if ctrl => self.set_volume(self.set.volume + 0.05),
                NamedKey::ArrowDown if ctrl => self.set_volume(self.set.volume - 0.05),
                NamedKey::ArrowUp => self.move_selection(-1),
                NamedKey::ArrowDown => self.move_selection(1),
                NamedKey::PageUp => self.move_selection(-page),
                NamedKey::PageDown => self.move_selection(page),
                NamedKey::Home => self.move_selection(i32::MIN),
                NamedKey::End => self.move_selection(i32::MAX),
                NamedKey::Enter if self.view != View::Queue => {
                    if let Some(&i) = self.marked.iter().min() {
                        self.activate(i);
                    }
                }
                NamedKey::Escape if self.group.is_some() => self.close_group(),
                NamedKey::Escape if self.view == View::Search && !self.query.is_empty() => self.set_query(String::new()),
                NamedKey::Backspace => self.close_group(),
                NamedKey::Enter => {
                    if let Some(i) = self.queue.items.iter().position(|i| self.selected.contains(&i.uid)) {
                        self.choose(i);
                    }
                }
                NamedKey::Delete if self.view == View::Queue => self.run(Cmd::RemoveSelected),
                _ => {}
            },
            Key::Character(c) => match (c.to_lowercase().as_str(), ctrl) {
                ("a", true) => self.run(Cmd::SelectAll),
                ("f", true) => self.show(View::Search),
                (_, true) => {}
                // Las teclas del reproductor clásico
                ("z", _) => self.act(Hit::Prev),
                ("x", _) => self.act(Hit::Play),
                ("c", _) => self.act(Hit::Pause),
                ("v", _) => self.act(Hit::Stop),
                ("b", _) => self.act(Hit::Next),
                ("s", _) => self.act(Hit::Shuffle),
                ("r", _) => self.act(Hit::Repeat),
                ("a", _) => self.press_ab(),
                ("k", _) => self.toggle_lyrics(),
                ("n", _) => self.toggle_analyzer(),
                ("l", _) => self.run(if shift { Cmd::OpenFolder(Add::Play) } else { Cmd::OpenFiles(Add::Play) }),
                _ => {}
            },
            _ => {}
        }
    }

    fn move_selection(&mut self, d: i32) {
        let n = self.row_count();
        if n == 0 {
            return;
        }
        let from = match self.view {
            View::Queue if self.selected.is_empty() => self.queue.cur.unwrap_or(0),
            _ => self.anchor,
        };
        let to = from.saturating_add_signed(d as isize).min(n - 1);
        self.select_row(to, false, false);
        self.reveal_row(to);
    }
}

/// Cómo se ve una fila.
#[derive(Default)]
struct Look {
    main: String,
    detail: String,
    right: String,
    strong: bool,
    selected: bool,
    faded: bool,
}

/// Rellena un rectángulo dentro del recorte.
fn fill(t: &mut Target, (x0, y0, x1, y1): (i32, i32, i32, i32), c: u32) {
    let (x0, x1) = (x0.max(t.clip.0) as usize, x1.min(t.clip.2).max(0) as usize);
    for y in y0.max(t.clip.1)..y1.min(t.clip.3) {
        if x0 < x1 {
            t.px[y as usize * t.w + x0..y as usize * t.w + x1].fill(c);
        }
    }
}

fn balance_text(b: f32) -> String {
    let p = (b.abs() * 100.0).round();
    match b {
        _ if p < 1.0 => tr("Balance: centro", "Balance: center").into(),
        _ if b < 0.0 => format!("Balance: {p}% {}", tr("izquierda", "left")),
        _ => format!("Balance: {p}% {}", tr("derecha", "right")),
    }
}

/// 3:05, 1:02:13
fn clock(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// Hilo que busca la letra y la carátula; si las canciones pasan rápido, solo las de la última.
fn start_finder(proxy: EventLoopProxy<Msg>) -> Sender<(u64, PathBuf)> {
    let (tx, rx) = channel::<(u64, PathBuf)>();
    std::thread::spawn(move || {
        while let Ok(first) = rx.recv() {
            let (uid, p) = rx.try_iter().last().unwrap_or(first);
            // Un archivo dañado puede hacer fallar al lector: que no se lleve el hilo
            let found = std::panic::catch_unwind(|| lyrics::load(&p)).unwrap_or_default();
            if proxy.send_event(Msg::Found(uid, Box::new(found))).is_err() {
                return;
            }
        }
    });
    tx
}

/// Hilo que lee las etiquetas de lo que se añade, por tandas.
fn start_scanner(proxy: EventLoopProxy<Msg>) -> Sender<Vec<(u64, PathBuf)>> {
    let (tx, rx) = channel::<Vec<(u64, PathBuf)>>();
    std::thread::spawn(move || {
        let mut done = HashSet::new();
        while let Ok(todo) = rx.recv() {
            let mut batch = Vec::new();
            let mut sent = Instant::now();
            for (uid, p) in todo {
                if !done.insert(uid) {
                    continue;
                }
                batch.push((uid, tags::read(&p)));
                if sent.elapsed() > Duration::from_millis(200) {
                    if proxy.send_event(Msg::Tags(std::mem::take(&mut batch))).is_err() {
                        return;
                    }
                    sent = Instant::now();
                }
            }
            if !batch.is_empty() && proxy.send_event(Msg::Tags(batch)).is_err() {
                return;
            }
        }
    });
    tx
}

impl ApplicationHandler<Msg> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let mon = el.primary_monitor().or_else(|| el.available_monitors().next());
        let (sf, mh) = mon.map_or((1.0, 1080), |m| (m.scale_factor(), m.size().height as i32));
        self.scale = if self.set.scale > 0 { self.set.scale.min(6) as i32 } else { (2.0 * sf).round() as i32 };
        // Que quepa en la pantalla
        while self.scale > 1 && self.layout().height() * self.scale > mh * 95 / 100 {
            self.scale -= 1;
        }
        let logo = image::load_from_memory(include_bytes!("../../images/icon.png")).ok().map(|i| i.thumbnail(64, 64).to_rgba8());
        let icon = logo.and_then(|i| Icon::from_rgba(i.to_vec(), i.width(), i.height()).ok());
        let mut attr = Window::default_attributes()
            .with_title("DurAmp")
            .with_decorations(false)
            .with_resizable(false)
            .with_window_icon(icon)
            .with_inner_size(self.size());
        // La posición guardada solo vale si ese monitor sigue conectado
        if let Some((x, y)) = self.set.window {
            let seen = el.available_monitors().any(|m| {
                let (p, s) = (m.position(), m.size());
                x + 100 > p.x && x + 100 < p.x + s.width as i32 && y >= p.y && y + 20 < p.y + s.height as i32
            });
            if seen {
                attr = attr.with_position(PhysicalPosition::new(x, y));
            }
        }
        let win = Rc::new(el.create_window(attr).expect("ventana"));
        let ctx = softbuffer::Context::new(win.clone()).expect("dibujo");
        self.surface = Some(softbuffer::Surface::new(&ctx, win.clone()).expect("dibujo"));
        self.window = Some(win);
        self.apply_on_top();
        self.resize();
        let proxy = self.proxy.clone();
        self.media = self.hwnd().and_then(|h| Media::new(h, move |k| drop(proxy.send_event(Msg::Key(k)))));
        let proxy = self.proxy.clone();
        self.taskbar = self.hwnd().and_then(|h| Taskbar::new(h, move |a| drop(proxy.send_event(Msg::Preview(a)))));
        self.apply_preview();
        self.scan(None);

        if let Some(h) = self.hwnd() {
            crate::win::close_on_shutdown(h);
        }
        self.incoming_at = Instant::now();
        let opening = self.incoming.iter().any(|p| !tags::has_ext(p, &["wsz", "zip"]));
        // Sigue donde quedó, en pausa
        if let (Some(c), true, false) = (self.queue.cur, self.set.position_ms > 0, opening) {
            self.play_at(c, self.set.position_ms, false);
        } else {
            self.follow();
        }
        self.redraw();
    }

    fn user_event(&mut self, _: &ActiveEventLoop, m: Msg) {
        match m {
            Msg::Files { paths, how } => {
                if paths.is_empty() {
                    self.say(tr("No se encontró música", "No music found").into());
                    return;
                }
                let known = |p: PathBuf| self.lib.find(&p).map_or_else(|| Item::new(p), |i| self.lib.tracks[i as usize].item());
                let items = paths.into_iter().map(known).collect();
                if self.view != View::Queue {
                    self.show(View::Queue);
                }
                if how == Add::Play {
                    self.stop();
                    self.queue.clear();
                    self.selected.clear();
                    self.scroll = 0;
                }
                let start = self.queue.items.is_empty();
                self.add_items(items, false);
                if start {
                    // En aleatorio, la primera también es al azar
                    let first = if self.queue.shuffle() {
                        self.queue.set_shuffle(true);
                        self.queue.first()
                    } else {
                        0
                    };
                    self.play_at(first, 0, true);
                }
                store::save_playlist(&self.queue.items);
            }
            Msg::Tags(v) => {
                let index: std::collections::HashMap<u64, usize> = self.queue.items.iter().enumerate().map(|(i, x)| (x.uid, i)).collect();
                for (uid, t) in v {
                    let Some(&i) = index.get(&uid) else { continue };
                    let it = &mut self.queue.items[i];
                    it.scanned = true;
                    if let Some(t) = t {
                        if !t.title.is_empty() {
                            it.title = t.title;
                        }
                        (it.artist, it.duration_ms, it.bitrate) = (t.artist, t.duration_ms, t.bitrate);
                    }
                }
                self.queue_changed();
            }
            Msg::Skin(p) => self.import_skin(&p),
            Msg::Root(p) => {
                self.scan(Some(p));
                self.show(View::Artists);
            }
            Msg::Scanning(n, total) => {
                if self.scanning.is_some() {
                    self.scanning = Some((n, total));
                    if self.lib.tracks.is_empty() {
                        self.rebuild();
                    } else {
                        self.say(format!("{} {n}/{total}", tr("Leyendo la música…", "Reading your music…")));
                    }
                }
            }
            Msg::Scanned(l) => self.scanned(l),
            Msg::Key(k) => self.media_key(k),
            Msg::Preview(a) => self.preview(a),
            Msg::Open(paths, at) => {
                if let Some(w) = &self.window {
                    w.set_minimized(false);
                    w.focus_window();
                }
                if !paths.is_empty() {
                    let several = !self.incoming.is_empty();
                    let together = self.arrived.is_some_and(|a| at.saturating_duration_since(a) < STRAGGLER);
                    self.arrived = Some(at);
                    if !together {
                        // Es otra apertura: reemplaza a la anterior aunque no haya llegado a sonar
                        self.incoming.clear();
                        self.late = false;
                    } else if !several {
                        self.late = true;
                    }
                    self.incoming.extend(paths);
                    if several {
                        // Llegan en cualquier orden
                        self.incoming.sort_by_cached_key(|p| p.to_string_lossy().to_lowercase());
                    }
                    self.incoming_at = Instant::now();
                }
            }
            Msg::SavePreset(p) => {
                let p = p.with_extension("json");
                store::write(&p.to_string_lossy(), &self.ana.s[..crate::phases::IN_PRESET]);
                self.say(format!("{}: {}", tr("Guardado", "Saved"), p.file_stem().unwrap_or_default().to_string_lossy()));
            }
            Msg::Found(uid, f) => {
                if self.panel.song == Some(uid) {
                    self.panel.set_found(*f);
                    self.refresh_cover();
                }
            }
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, e: WindowEvent) {
        match e {
            WindowEvent::CloseRequested => self.exit = true,
            WindowEvent::RedrawRequested => self.present((0, self.canvas.h)),
            WindowEvent::Resized(s) => {
                self.minimized = s.width == 0 || s.height == 0;
                self.rows_dirty = true;
            }
            WindowEvent::ScaleFactorChanged { mut inner_size_writer, .. } => {
                let _ = inner_size_writer.request_inner_size(self.size());
            }
            WindowEvent::Focused(f) => {
                self.focused = f;
                if f && self.scanned_at.elapsed() > RESCAN && self.scanning.is_none() {
                    self.scan(None);
                }
            }
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::CursorMoved { position: p, .. } => {
                self.mouse = (p.x as f32 / self.scale as f32, p.y as f32 / self.scale as f32);
                self.mouse_inside = true;
                self.drag();
            }
            WindowEvent::CursorLeft { .. } => self.mouse_inside = false,
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => match state {
                ElementState::Pressed => self.press(),
                ElementState::Released => self.release(),
            },
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Right, .. } => match (self.hit(), self.row_at()) {
                (Some(Hit::Rows), Some(i)) if self.view != View::Queue => {
                    if !self.marked.contains(&i) {
                        self.select_row(i, false, false);
                    }
                    self.redraw();
                    self.library_menu(i);
                }
                (Some(Hit::Rows), Some(i)) => {
                    if !self.selected.contains(&self.queue.items[i].uid) {
                        self.select_row(i, false, false);
                    }
                    self.row_menu(i);
                }
                (Some(Hit::Analyzer), _) => self.analyzer_menu(),
                (Some(_), _) => self.main_menu(),
                _ => {}
            },
            WindowEvent::MouseWheel { delta, .. } => {
                let d = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
                };
                if self.mouse.1 < PANEL as f32 {
                    self.set_volume(self.set.volume + d * 0.04);
                } else if self.layout().middle == Middle::Lyrics && self.mouse.1 < 2.0 * PANEL as f32 {
                    self.panel.wheel(-d * 2.0);
                } else {
                    self.scroll_by((-d * 3.0).round() as i32);
                }
            }
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } if event.state == ElementState::Pressed => {
                // Mantener presionado solo repite lo que tiene sentido repetir
                if !event.repeat || matches!(event.logical_key, Key::Named(n) if n != NamedKey::Space && n != NamedKey::Enter) || self.view == View::Search {
                    if !self.type_query(&event.logical_key, event.text.as_deref()) {
                        self.key(event.logical_key);
                    }
                }
            }
            WindowEvent::DroppedFile(p) => self.dropped.push(p),
            _ => {}
        }
        self.next_tick = self.next_tick.min(Instant::now() + Duration::from_millis(8));
        if self.exit {
            self.save();
            el.exit();
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if self.exit {
            return;
        }
        if !self.dropped.is_empty() {
            let d = std::mem::take(&mut self.dropped);
            self.open_paths(d, Add::Append);
        }
        let now = Instant::now();
        if now >= self.next_tick {
            self.open_incoming();
            self.audio_events();
            if self.pressed == Some(Hit::Vis) && now - self.pressed_at > LONG_PRESS && self.hit() == Some(Hit::Vis) {
                self.pressed = None;
                self.toggle_analyzer();
            }
            if self.ab.is_some_and(|ab| self.mode == Mode::Stop || self.queue.current().map(|i| i.uid) != Some(ab.0)) {
                self.clear_ab();
            }
            self.update_media();
            self.find_panel();
            self.update_taskbar();
            let busy = !self.minimized && self.redraw();
            let busy = busy || self.set.preview == VISUALIZER && self.mini_at.is_some_and(|t| t.elapsed() < Duration::from_secs(1));
            self.next_tick = now + Duration::from_millis(if busy { 33 } else { 110 });
        }
        el.set_control_flow(ControlFlow::WaitUntil(self.next_tick));
    }
}
