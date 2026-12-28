//! La ventana: une la lista, el audio y el dibujo, y atiende ratón, teclado y menús.

use crate::audio::{Audio, Event};
use crate::eq::{EqSettings, BANDS, FREQS, PRESETS};
use crate::queue::{Item, Queue, Sort};
use crate::skin::{Sheet, Skin, BUNDLED};
use crate::store::{self, Settings};
use crate::tags::{self, Tags};
use crate::text::{blend, Target, Text};
use crate::tr;
use crate::view::{self, Hit, Layout, Mode, Scene, PANEL, W};
use crate::vis::{self, Vis};
use crate::win::{popup, Menu};
use std::collections::HashSet;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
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

/// Lo que llega desde otros hilos.
pub enum Msg {
    Files { paths: Vec<PathBuf>, how: Add },
    Tags(Vec<(u64, Option<Tags>)>),
    Skin(PathBuf),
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
    Skin(String),
    ImportSkin,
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
    Reveal(usize),
}

type Surface = softbuffer::Surface<Rc<Window>, Rc<Window>>;

pub struct App {
    proxy: EventLoopProxy<Msg>,
    args: Vec<PathBuf>,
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
            proxy,
            args,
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
        app
    }

    // ------------------------------------------------------------ reproducción

    fn play_at(&mut self, i: usize, at_ms: u64, playing: bool) {
        self.queue.cur = Some(i);
        let it = &self.queue.items[i];
        self.audio.load(it.uid, &it.path, at_ms);
        self.audio.set_playing(playing);
        self.mode = if playing { Mode::Play } else { Mode::Pause };
        self.marquee = 0;
        self.follow();
        self.queue_changed();
    }

    /// El usuario eligió esta fila.
    fn choose(&mut self, i: usize) {
        self.queue.items[i].failed = false;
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
            self.audio.load(it.uid, &it.path, ms.min(self.duration().saturating_sub(200)));
        }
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
            self.set.skin = name;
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
        self.menu(vec![
            Menu::Item(tr("Abrir archivos…\tL", "Open files…\tL").into(), Cmd::OpenFiles(Add::Play)),
            Menu::Item(tr("Abrir carpeta…\tMayús+L", "Open folder…\tShift+L").into(), Cmd::OpenFolder(Add::Play)),
            Menu::Sep,
            Menu::Sub("Skins".into(), sk),
            Menu::Sub(tr("Tamaño", "Size").into(), sizes),
            Menu::Check(tr("Siempre visible", "Always on top").into(), self.set.on_top, Cmd::OnTop),
            Menu::Sep,
            Menu::Item(tr("Acerca de…", "About…").into(), Cmd::About),
            Menu::Item(tr("Salir", "Exit").into(), Cmd::Quit),
        ]);
    }

    fn row_menu(&mut self, i: usize) {
        self.menu(vec![
            Menu::Item(tr("Reproducir", "Play").into(), Cmd::PlayRow(i)),
            Menu::Item(tr("Reproducir a continuación", "Play next").into(), Cmd::PlayNext),
            Menu::Item(tr("Quitar de la lista\tSupr", "Remove from the list\tDel").into(), Cmd::RemoveSelected),
            Menu::Sep,
            Menu::Item(tr("Mostrar en la carpeta", "Show in folder").into(), Cmd::Reveal(i)),
        ]);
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
            Cmd::Skin(n) => self.use_skin(n),
            Cmd::About => {
                let text = format!(
                    "DurAmp Pixel Player {}\n\n{} Juanito Durán\ngithub.com/juanitoduran171/DurAmp-Pixel-Player\n\n{}",
                    env!("CARGO_PKG_VERSION"),
                    tr("Hecho por", "Made by"),
                    tr("Licencia MIT (el logo no está incluido en la licencia).", "MIT License (the logo is not covered by the license).")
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
                if let Some(c) = self.queue.cur {
                    self.scroll = c.saturating_sub(2).min(self.max_scroll());
                    self.rows_dirty = true;
                }
            }
            Cmd::SelectAll => {
                self.selected = self.queue.items.iter().map(|i| i.uid).collect();
                self.rows_dirty = true;
            }
            Cmd::SelectNone => {
                self.selected.clear();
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
            Cmd::Reveal(i) => {
                use std::os::windows::process::CommandExt;
                let p = &self.queue.items[i].path;
                let _ = std::process::Command::new("explorer").raw_arg(format!("/select,\"{}\"", p.display())).spawn();
            }
        }
    }

    // ------------------------------------------------------------ ventana

    fn layout(&self) -> Layout {
        Layout { eq: self.set.show_eq, list: self.set.show_list.then_some(self.set.list_h) }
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
        self.layout().rows().map_or(0, |r| ((r.3 - r.1) / ROW) as usize)
    }

    fn max_scroll(&self) -> usize {
        self.queue.items.len().saturating_sub(self.visible_rows())
    }

    /// Mantiene a la vista la canción que suena.
    fn follow(&mut self) {
        if let Some(c) = self.queue.cur {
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

    fn scroll_by(&mut self, d: i32) {
        self.scroll = self.scroll.saturating_add_signed(d as isize).min(self.max_scroll());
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

        let layout = self.layout();
        let title = self.title();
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
                dur_ms: self.duration(),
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
        if let Some(range) = changed {
            self.canvas = c;
            self.rows_dirty = false;
            self.present(range);
        }
        shown || self.mode == Mode::Play && vis_mode != vis::Mode::Off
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
                    let whole = buf.age() == 0 || list.is_some_and(|l| range.0 < l.3 as usize && range.1 > l.1 as usize);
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
        let Some(r) = self.layout().rows().filter(|_| (y0, y1) == (0, h)) else { return };
        let k = self.scale;
        let clip = (r.0 * k, (r.1 * k).min(h as i32), (r.2 * k).min(w as i32), (r.3 * k).min(h as i32));
        let mut t = Target { px: out, w, clip };
        let (size, pad) = (11.5 * k as f32, 3 * k);
        let skin = self.skin.clone();
        if self.queue.items.is_empty() {
            let msg = tr("Arrastra aquí tu música, o pulsa ADD", "Drop your music here, or press ADD");
            let x = clip.0 as f32 + ((clip.2 - clip.0) as f32 - self.text.width(msg, size)) / 2.0;
            self.text.draw(&mut t, msg, x, (clip.1 + clip.3) / 2, size, blend(skin.normal, skin.normal_bg, 100));
            return;
        }
        let rows = self.queue.items.iter().enumerate().skip(self.scroll).take(self.visible_rows() + 1);
        for (n, (i, it)) in rows.enumerate() {
            let y = clip.1 + n as i32 * ROW * k;
            if self.selected.contains(&it.uid) {
                for yy in y..(y + ROW * k).min(clip.3) {
                    let a = yy as usize * w;
                    t.px[a + clip.0 as usize..a + clip.2 as usize].fill(skin.selected_bg);
                }
            }
            let mut color = if Some(i) == self.queue.cur { skin.current } else { skin.normal };
            if it.failed {
                color = blend(color, skin.normal_bg, 140);
            }
            let base = y + (10.4 * k as f32).round() as i32;
            let mut right = (clip.2 - pad) as f32;
            if it.duration_ms > 0 {
                let d = clock(it.duration_ms);
                right -= self.text.width(&d, size);
                self.text.draw(&mut t, &d, right, base, size, color);
                right -= 2.0 * pad as f32;
            }
            let x = (clip.0 + pad) as f32;
            let label = self.text.fit(&format!("{}. {}", i + 1, it.label()), size, right - x);
            self.text.draw(&mut t, &label, x, base, size, color);
        }
    }

    // ------------------------------------------------------------ ratón

    fn hit(&self) -> Option<Hit> {
        view::hit(self.layout(), self.mouse.0.floor() as i32, self.mouse.1.floor() as i32)
    }

    fn row_at(&self) -> Option<usize> {
        let r = self.layout().rows()?;
        let i = self.scroll + ((self.mouse.1 as i32 - r.1).max(0) / ROW) as usize;
        (i < self.queue.items.len()).then_some(i)
    }

    fn press(&mut self) {
        let Some(h) = self.hit() else { return };
        let row = if h == Hit::Rows { self.row_at() } else { None };
        let now = Instant::now();
        let key = row.unwrap_or(usize::MAX);
        let double = self.last_click.is_some_and(|l| l.0 == h && l.1 == key && now - l.2 < DOUBLE_CLICK);
        self.last_click = (!double).then_some((h, key, now));
        match h {
            Hit::Drag => {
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
        self.drag();
    }

    fn select_row(&mut self, i: usize, ctrl: bool, shift: bool) {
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
                self.rows_dirty = true;
            }
            Some(Hit::Resize) => {
                let mut h = y as i32 + 8 - l.list_y();
                // Sin pasar del borde inferior de la pantalla
                let bottom = self.hwnd().and_then(crate::win::work_area).map(|a| a.1);
                let top = self.window.as_ref().and_then(|w| w.outer_position().ok()).map(|p| p.y);
                if let (Some(b), Some(t)) = (bottom, top) {
                    h = h.min((b - t) / self.scale - l.list_y());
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
                self.set.show_eq = !self.set.show_eq;
                self.resize();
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
            Hit::Add => self.menu(vec![
                item("Archivos…", "Files…", Cmd::OpenFiles(Add::Append)),
                item("Una carpeta…", "A folder…", Cmd::OpenFolder(Add::Append)),
            ]),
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
                NamedKey::Enter => {
                    if let Some(i) = self.queue.items.iter().position(|i| self.selected.contains(&i.uid)) {
                        self.choose(i);
                    }
                }
                NamedKey::Delete => self.run(Cmd::RemoveSelected),
                _ => {}
            },
            Key::Character(c) => match (c.to_lowercase().as_str(), ctrl) {
                ("a", true) => self.run(Cmd::SelectAll),
                (_, true) => {}
                // Las teclas del reproductor clásico
                ("z", _) => self.act(Hit::Prev),
                ("x", _) => self.act(Hit::Play),
                ("c", _) => self.act(Hit::Pause),
                ("v", _) => self.act(Hit::Stop),
                ("b", _) => self.act(Hit::Next),
                ("s", _) => self.act(Hit::Shuffle),
                ("r", _) => self.act(Hit::Repeat),
                ("l", _) => self.run(if shift { Cmd::OpenFolder(Add::Play) } else { Cmd::OpenFiles(Add::Play) }),
                _ => {}
            },
            _ => {}
        }
    }

    fn move_selection(&mut self, d: i32) {
        let n = self.queue.items.len();
        if n == 0 {
            return;
        }
        let from = if self.selected.is_empty() { self.queue.cur.unwrap_or(0) } else { self.anchor };
        let to = from.saturating_add_signed(d as isize).min(n - 1);
        self.select_row(to, false, false);
        self.reveal_row(to);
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

        let args = std::mem::take(&mut self.args);
        let opening = args.iter().any(|p| !tags::has_ext(p, &["wsz", "zip"]));
        self.open_paths(args, Add::Play);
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
                let items = paths.into_iter().map(Item::new).collect();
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
            WindowEvent::Focused(f) => self.focused = f,
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::CursorMoved { position: p, .. } => {
                self.mouse = (p.x as f32 / self.scale as f32, p.y as f32 / self.scale as f32);
                self.drag();
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => match state {
                ElementState::Pressed => self.press(),
                ElementState::Released => self.release(),
            },
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Right, .. } => match (self.hit(), self.row_at()) {
                (Some(Hit::Rows), Some(i)) => {
                    if !self.selected.contains(&self.queue.items[i].uid) {
                        self.select_row(i, false, false);
                    }
                    self.row_menu(i);
                }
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
                } else {
                    self.scroll_by((-d * 3.0).round() as i32);
                }
            }
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } if event.state == ElementState::Pressed => {
                // Mantener presionado solo repite lo que tiene sentido repetir
                if !event.repeat || matches!(event.logical_key, Key::Named(n) if n != NamedKey::Space && n != NamedKey::Enter) {
                    self.key(event.logical_key);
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
            self.audio_events();
            let busy = !self.minimized && self.redraw();
            self.next_tick = now + Duration::from_millis(if busy { 33 } else { 110 });
        }
        el.set_control_flow(ControlFlow::WaitUntil(self.next_tick));
    }
}
