//! Panel del analizador Seven Phases: el dibujo de Display (src/sa.display.h), a la resolución de la ventana.

use crate::phases::*;
use crate::text::{blend, Target, Text};
use crate::tr;
use crate::win::Menu;
use std::time::Instant;

const BAR_PAD: i32 = 2;
/// Margen alrededor de la rejilla: a los lados y arriba y abajo
const PAD: (i32, i32) = (24, 16);
/// Ancho del original; si la ventana es más pequeña, se dibuja a tamaño real para que el texto se lea
const WIDTH: f32 = 653.0;
const DECADES: [(f64, bool); 27] = [
    (25., true), (40., false), (50., true), (60., false), (70., false), (80., false), (90., false), (100., true), (200., true),
    (300., false), (400., false), (500., true), (600., false), (700., false), (800., false), (900., false), (1000., true),
    (2000., true), (3000., false), (4000., false), (5000., true), (6000., false), (7000., false), (8000., false),
    (9000., false), (10000., true), (20000., true),
];
const FONT: f32 = 11.5;

#[derive(Clone)]
pub enum Cmd {
    Set(usize, i32),
    Load(Preset),
    Color(usize),
    DefaultColors,
    Save,
    Delete(std::path::PathBuf),
    Reset,
    Freeze,
    Close,
}

/// La rejilla, en px del original.
#[derive(Clone, Copy, Default)]
struct Grid {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    bar: i32,
    /// px por dB
    level: f64,
}

pub struct Analyzer {
    pub s: [i32; COUNT],
    pub frozen: bool,
    filters: Filters,
    meters: Meters,
    levels: Levels,
    built: (u32, i32),
    pending: Vec<[f32; 2]>,
    last: Instant,
    owed: f32, // ms sin repartir todavía en vueltas de POLL_MS

    size: (usize, usize),
    k: f32,
    grid: Grid,
    back: Vec<u32>,
    image: Vec<u32>,
    pointer: Option<(f32, f32)>,
    dirty: bool,
}

impl Analyzer {
    /// `saved`: los ajustes guardados; vacío la primera vez.
    pub fn new(saved: &[i32]) -> Analyzer {
        let s = std::array::from_fn(|i| match saved.get(i) {
            Some(&v) if saved.len() == COUNT => clamp(i, v),
            _ if i < IN_PRESET => LOGIC[i],
            _ => COLORS[i - IN_PRESET] as i32,
        });
        let filters = Filters::new(48000, s[BANDS_PER_OCTAVE] as usize);
        Analyzer {
            s,
            frozen: false,
            meters: Meters::new(filters.bands),
            levels: Levels::default(),
            built: (0, 0),
            filters,
            pending: Vec::new(),
            last: Instant::now(),
            owed: 0.0,
            size: (0, 0),
            k: 1.0,
            grid: Grid::default(),
            back: Vec::new(),
            image: Vec::new(),
            pointer: None,
            dirty: true,
        }
    }

    pub fn set(&mut self, i: usize, v: i32) {
        self.s[i] = clamp(i, v);
        self.size = (0, 0);
    }

    pub fn load(&mut self, p: &Preset) {
        (0..IN_PRESET).for_each(|i| self.set(i, p[i]));
    }

    pub fn reset(&mut self) {
        self.meters.reset();
        self.dirty = true;
    }

    pub fn freeze(&mut self) {
        self.frozen = !self.frozen;
        self.dirty = true;
    }

    /// Pasa por los filtros lo que sonó desde la última vez; en pausa entra silencio y los medidores caen.
    pub fn feed(&mut self, take: impl FnOnce(&mut Vec<[f32; 2]>) -> u32, playing: bool) {
        let ms = std::mem::replace(&mut self.last, Instant::now()).elapsed().as_secs_f32() * 1000.0;
        let rate = take(&mut self.pending);
        self.advance(ms, rate, playing);
    }

    fn advance(&mut self, ms: f32, rate: u32, playing: bool) {
        let want = (rate, self.s[BANDS_PER_OCTAVE]);
        if self.built != want {
            self.built = want;
            self.filters = Filters::new(rate, want.1 as usize);
            self.meters = Meters::new(self.filters.bands);
            self.size = (0, 0);
        }
        if ms > 500.0 {
            // Estuvo oculto o con un menú abierto: se sigue desde ahora
            self.pending.clear();
            self.owed = 0.0;
            return;
        }
        self.owed += ms;
        let polls = (self.owed / POLL_MS as f32) as usize;
        if polls == 0 {
            return;
        }
        self.owed -= (polls * POLL_MS as usize) as f32;
        if !playing {
            self.pending.clear();
            self.pending.resize((rate * POLL_MS / 1000) as usize * polls, [0.0; 2]);
        }
        let mut now = None;
        for i in 0..polls {
            let part = self.pending.len() * i / polls..self.pending.len() * (i + 1) / polls;
            self.filters.process(&self.pending[part], self.s[INPUT_CHANNEL]);
            now = Some(self.meters.poll(&mut self.filters, &self.s));
        }
        self.pending.clear();
        if let Some(l) = now.filter(|_| !self.frozen) {
            // Por debajo de la rejilla no se ve nada: que quedarse quieto cuente como quieto
            let floor = (self.s[LEVEL_CEIL] - self.s[LEVEL_RANGE]) as f64 - 20.0;
            let shown = |v: &Vec<f64>| v.iter().map(|x| x.max(floor)).collect();
            let l = Levels { peak: shown(&l.peak), hold: shown(&l.hold), avrg: shown(&l.avrg) };
            if l != self.levels {
                self.levels = l;
                self.dirty = true;
            }
        }
    }

    /// `pointer`: px de la ventana desde la esquina del panel. Devuelve si la imagen cambió.
    pub fn render(&mut self, text: &mut Text, w: usize, h: usize, pointer: Option<(f32, f32)>) -> bool {
        if self.size != (w, h) {
            self.size = (w, h);
            self.k = (w as f32 / WIDTH).max(1.0);
            self.draw_back(text);
            self.dirty = true;
        }
        if self.pointer != pointer {
            self.pointer = pointer;
            self.dirty = true;
        }
        if !std::mem::take(&mut self.dirty) {
            return false;
        }
        let mut px = std::mem::take(&mut self.image);
        px.clone_from(&self.back);
        let mut t = Target { px: &mut px, w, clip: (0, 0, w as i32, h as i32) };
        self.draw_levels(&mut t);
        t.clip = (0, 0, w as i32, h as i32);
        self.draw_pointer(&mut t, text);
        if self.frozen {
            let c = over(self.back[0], self.s[GRID_LABEL_COLOR]);
            text.draw(&mut t, tr("CONGELADO", "FROZEN"), (self.grid.x + 4) as f32 * self.k, (12.0 * self.k) as i32, FONT * self.k, c);
        }
        self.image = px;
        true
    }

    /// Copia la imagen en la ventana, con el panel empezando en la fila `y0`.
    pub fn draw(&self, t: &mut Target, y0: i32) {
        let (w, h) = self.size;
        let n = w.min(t.w);
        for y in y0.max(t.clip.1)..(y0 + h as i32).min(t.clip.3) {
            let (d, s) = (y as usize * t.w, (y - y0) as usize * w);
            t.px[d..d + n].copy_from_slice(&self.image[s..s + n]);
        }
    }

    fn draw_back(&mut self, text: &mut Text) {
        let ((w, h), k, s) = (self.size, self.k, &self.s);
        let (a, b) = (s[BKG_TOP_COLOR] as u32 & 0xFFFFFF, s[BKG_BOTTOM_COLOR] as u32 & 0xFFFFFF);
        // Degradado diagonal, de la esquina de arriba a la de abajo
        let ramp: Vec<u32> = (0..256).map(|i| blend(a, b, i)).collect();
        self.back.clear();
        self.back.extend((0..w * h).map(|i| ramp[((i % w * 255 / w) + (i / w * 255 / h)) / 2]));

        let (w0, h0, n) = ((w as f32 / k) as i32, (h as f32 / k) as i32, self.filters.bands as i32);
        let bar = ((w0 - 2 * PAD.0 - BAR_PAD - 1) / n - BAR_PAD).max(1);
        let gw = 1 + BAR_PAD + n * (bar + BAR_PAD);
        let gh = h0 - 2 * PAD.1;
        self.grid = Grid { x: (w0 - gw) / 2, y: PAD.1, w: gw, h: gh, bar, level: (gh - BAR_PAD * 2 - 2) as f64 / s[LEVEL_RANGE] as f64 };
        let g = self.grid;
        let mut t = Target { px: &mut self.back, w, clip: (0, 0, w as i32, h as i32) };
        // Líneas de un px entero, para que queden nítidas
        let th = k.round().max(1.0);
        let at = |v: i32| (v as f32 * k).round();
        let (x0, y0, x1, y1) = (at(g.x), at(g.y), at(g.x + g.w), at(g.y + g.h));
        let border = s[GRID_BORDER_COLOR];
        rect(&mut t, x0, y0, x1 + th, y0 + th, border);
        rect(&mut t, x0, y1, x1 + th, y1 + th, border);
        rect(&mut t, x0, y0 + th, x0 + th, y1, border);
        rect(&mut t, x1, y0 + th, x1 + th, y1, border);
        let size = FONT * k;
        let label = |t: &mut Target, text: &mut Text, s_: &str, x: f32, base: f32| {
            let i = (base.max(0.0) as usize).min(h - 1) * w + (x.max(0.0) as usize).min(w - 1);
            let c = over(t.px[i], s[GRID_LABEL_COLOR]);
            text.draw(t, s_, x, base as i32, size, c);
        };

        let r1 = 1.0 / self.filters.freq_min;
        let r2 = 1.0 / (r1 * self.filters.freq_max).ln();
        let x = BAR_PAD + g.bar / 2;
        let octaves: Vec<(f64, bool)> = (0..10).map(|i| (31.25 * (1 << i) as f64, true)).collect();
        let mut free = f32::MIN;
        for &(f, named) in if s[FREQ_GRID_TYPE] == 0 { &DECADES[..] } else { &octaves } {
            let xx = 1 + x + ((g.w - x * 2 - 2) as f64 * r2 * (f * r1).ln() + 0.5) as i32;
            if xx <= 0 || xx >= g.w {
                continue; // con frecuencias de muestreo bajas no todas caben
            }
            let xx = at(g.x + xx);
            rect(&mut t, xx, y0 + th, xx + th, y1, s[GRID_LINE_COLOR]);
            let l = freq_text(f);
            let lw = text.width(&l, size);
            if named && xx - lw / 2.0 > free {
                label(&mut t, text, &l, xx - lw / 2.0, y1 + 12.0 * k);
                free = xx + lw / 2.0 + 2.0 * k;
            }
        }
        let (top, step) = (s[LEVEL_CEIL], s[LEVEL_GRID]);
        let mut level = top.div_euclid(step) * step;
        while level > top - s[LEVEL_RANGE] {
            let y = at(g.y + BAR_PAD + 1 + (g.level * (top - level) as f64) as i32);
            if level < top {
                rect(&mut t, x0 + th, y, x1, y + th, s[GRID_LINE_COLOR]);
            }
            let l = level.to_string();
            let lw = text.width(&l, size);
            label(&mut t, text, &l, x0 - lw - 3.0 * k, y + 4.0 * k);
            label(&mut t, text, &l, x1 + 4.0 * k, y + 4.0 * k);
            level -= step;
        }
    }

    fn draw_levels(&self, t: &mut Target) {
        let (g, k, s, l) = (self.grid, self.k, &self.s, &self.levels);
        let n = l.peak.len();
        if n < 2 || n != self.filters.bands {
            return;
        }
        let at = |v: i32| (v as f32 * k).round() as i32;
        let y0 = g.y + BAR_PAD + 1;
        let h = g.h - BAR_PAD * 2 - 1;
        t.clip = (at(g.x + BAR_PAD).max(0), at(y0), at(g.x + g.w - BAR_PAD - 1).min(t.clip.2), at(y0 + h).min(t.clip.3));
        let y_of = |v: f64| (y0 as f64 + g.level * (s[LEVEL_CEIL] as f64 - v)) as f32;
        let step = g.bar + BAR_PAD;
        let bw = g.bar.max((step + 1) >> 1);
        let bars = |t: &mut Target, v: &[f64], thin: Option<i32>, color: i32| {
            for (i, &v) in v.iter().enumerate() {
                let (x, y) = ((g.x + BAR_PAD + 1 + i as i32 * step) as f32 - 0.5, y_of(v));
                let bottom = thin.map_or((y0 + h) as f32, |d| y + d as f32);
                rect(t, x * k, y * k, (x + bw as f32) * k, bottom * k, color);
            }
        };
        let curve = |t: &mut Target, v: &[f64], width: i32, color: i32, filled: bool| {
            // Un punto de más a cada lado, para que la curva llegue a los bordes
            let x = |i: i32| (g.x + BAR_PAD) as f32 + (bw + 1) as f32 * 0.5 + (i * step) as f32 - 0.5;
            let mut p: Vec<(f32, f32)> = v.iter().enumerate().map(|(i, &v)| (x(i as i32), y_of(v) - 0.5)).collect();
            let (a, b, c, d) = (p[0], p[1], p[n - 2], p[n - 1]);
            p.insert(0, (a.0 - (step + BAR_PAD) as f32, a.1 * 2.0 - b.1));
            p.push((d.0 + (step + BAR_PAD) as f32, if c.1 < d.1 { d.1 * 2.0 - c.1 } else { d.1 }));
            let p: Vec<_> = spline(&p).into_iter().map(|p| (p.0 * k, p.1 * k)).collect();
            stroke(t, &p, 0.667 * (0.5 + width as f32) * k, color, filled);
        };
        let line = |t: &mut Target, v: &[f64], kind: usize, size: usize, color: usize| match s[kind] {
            0 => bars(t, v, Some(s[size]), s[color]),
            kind => curve(t, v, s[size], s[color], kind == 2),
        };
        let peak = |t: &mut Target| {
            if s[PEAK_ENABLE] != 0 {
                bars(t, &l.peak, None, s[PEAK_COLOR]);
            }
        };
        // La retención rellena va detrás de las barras
        if s[HOLD_BAR_TYPE] != 2 {
            peak(t);
        }
        if s[HOLD_ENABLE] != 0 {
            line(t, &l.hold, HOLD_BAR_TYPE, HOLD_BAR_SIZE, HOLD_COLOR);
        }
        if s[HOLD_BAR_TYPE] == 2 {
            peak(t);
        }
        if s[AVRG_ENABLE] != 0 {
            line(t, &l.avrg, AVRG_BAR_TYPE, AVRG_BAR_SIZE, AVRG_COLOR);
        }
    }

    /// Frecuencia y nivel bajo el puntero.
    fn draw_pointer(&self, t: &mut Target, text: &mut Text) {
        let (g, k, s) = (self.grid, self.k, &self.s);
        let Some((px, py)) = self.pointer else { return };
        let (x, y) = (px / k - g.x as f32, py / k - g.y as f32);
        if x < 0.0 || y < 0.0 || x >= g.w as f32 || y >= g.h as f32 {
            return;
        }
        let bar = BAR_PAD + g.bar / 2;
        let f = &self.filters;
        let freq = f.freq_min * ((f.freq_max / f.freq_min).ln() * (x as f64 - bar as f64) / (g.w - bar * 2 - 2) as f64).exp();
        let level = s[LEVEL_CEIL] as f64 - (y as f64 - 1.0) / g.level;
        let label = format!("{:.0} Hz, {level:.1} dB", freq);
        let color = s[GRID_LABEL_COLOR];
        let th = k.round().max(1.0);
        rect(t, px.floor(), (g.y + 1) as f32 * k, px.floor() + th, (g.y + g.h) as f32 * k, color);
        let size = FONT * k;
        let w = text.width(&label, size) + 8.0 * k;
        let (right, top) = ((g.x + g.w - BAR_PAD) as f32 * k, (g.y + BAR_PAD) as f32 * k);
        rect(t, right - w, top, right, top + 16.0 * k, color | 0xE0000000u32 as i32);
        let ink = blend(s[BKG_TOP_COLOR] as u32 & 0xFFFFFF, s[BKG_BOTTOM_COLOR] as u32 & 0xFFFFFF, 128);
        text.draw(t, &label, right - w + 4.0 * k, (top + 12.0 * k) as i32, size, ink);
    }

    // ------------------------------------------------------------ opciones

    /// Menú con todas las opciones del original; `own`: presets guardados por el usuario.
    pub fn menu(&self, own: Vec<(String, std::path::PathBuf, Preset)>) -> Vec<Menu<Cmd>> {
        let s = &self.s;
        let current: Preset = std::array::from_fn(|i| s[i]);
        let on = |i: usize, name: &str| Menu::Check(name.into(), s[i] != 0, Cmd::Set(i, (s[i] == 0) as i32));
        let list = |i: usize, name: &str, v: &[i32], show: &dyn Fn(i32) -> String| {
            let mut v = v.to_vec();
            if !v.contains(&s[i]) {
                v.push(s[i]);
                v.sort();
            }
            let items = v.into_iter().map(|v| Menu::Check(show(v), v == s[i], Cmd::Set(i, v))).collect();
            Menu::Sub(format!("{name}: {}", show(s[i])), items)
        };
        let pick = |i: usize, name: &str, names: &[&str]| {
            let v: Vec<i32> = (0..names.len() as i32).collect();
            list(i, name, &v, &|v| names[v as usize].to_string())
        };
        let num = |v: i32| v.to_string();
        let secs = |v: i32| format!("{:.1}", v as f32 / 1000.0);
        let decay = [1, 2, 3, 4, 5, 6, 8, 10, 12, 15, 18, 20, 24, 30, 40, 48, 60];
        let time = [100, 200, 300, 500, 1000, 1500, 2000, 3000, 4000, 6000, 8000, 10000, 15000, 20000];
        let kinds = ["Bars", "Curve", "Curve Fill"];
        let every = |a: i32, b: i32, step: usize| (a..=b).step_by(step).collect::<Vec<i32>>();

        let mut presets = vec![Menu::Check("Default".into(), current == default_preset(), Cmd::Load(default_preset()))];
        presets.extend(PRESETS.iter().map(|p| Menu::Check(p.0.into(), current == p.1, Cmd::Load(p.1))));
        presets.push(Menu::Sep);
        presets.extend(own.iter().map(|p| Menu::Check(p.0.clone(), current == p.2, Cmd::Load(p.2))));
        presets.push(Menu::Item(tr("Guardar como…", "Save as…").into(), Cmd::Save));
        if !own.is_empty() {
            presets.push(Menu::Sub(tr("Borrar", "Delete").into(), own.into_iter().map(|p| Menu::Item(p.0, Cmd::Delete(p.1))).collect()));
        }
        let mut colors: Vec<_> = ["Peak", "Peak Hold", "Average", "Grid Border", "Grid Line", "Grid Label", "Background A", "Background B"]
            .iter()
            .enumerate()
            .map(|(n, name)| {
                let i = IN_PRESET + n;
                let mut m = vec![Menu::Item(tr("Elegir color…", "Pick a color…").into(), Cmd::Color(i))];
                if i < BKG_TOP_COLOR {
                    let alpha = s[i] as u32 >> 24;
                    m.push(Menu::Sep);
                    m.extend((1..=10).rev().map(|p| {
                        let a = (p * 255 + 5) / 10;
                        let near = (alpha * 10 + 127) / 255 == p;
                        Menu::Check(format!("{} {}%", tr("Opacidad", "Opacity"), p * 10), near, Cmd::Set(i, (a << 24 | s[i] as u32 & 0xFFFFFF) as i32))
                    }));
                }
                Menu::Sub(name.to_string(), m)
            })
            .collect();
        colors.extend([Menu::Sep, Menu::Item(tr("Colores por defecto", "Default colors").into(), Cmd::DefaultColors)]);

        vec![
            Menu::Sub("Presets".into(), presets),
            Menu::Sep,
            pick(INPUT_CHANNEL, "Channel", &["Left", "Right", "Both", "Mix"]),
            Menu::Sub("Peak".into(), vec![on(PEAK_ENABLE, "On"), list(PEAK_DECAY, "Decay (dB/s)", &decay, &num)]),
            Menu::Sub(
                "Peak Hold".into(),
                vec![
                    on(HOLD_ENABLE, "On"),
                    on(HOLD_INFINITE, "Infinite"),
                    list(HOLD_TIME, "Time (s)", &[&[0], &time[..]].concat(), &secs),
                    list(HOLD_DECAY, "Decay (dB/s)", &decay, &num),
                    pick(HOLD_BAR_TYPE, "Show As", &kinds),
                    list(HOLD_BAR_SIZE, "Size (px)", &every(1, 4, 1), &num),
                ],
            ),
            Menu::Sub(
                "Average".into(),
                vec![
                    on(AVRG_ENABLE, "On"),
                    list(AVRG_TIME, "Time (s)", &time, &secs),
                    list(AVRG_SLOPE, "Slope (dB/oct)", &every(-6, 12, 1), &|v| format!("{:.1}", v as f32 * 0.5)),
                    pick(AVRG_BAR_TYPE, "Show As", &kinds),
                    list(AVRG_BAR_SIZE, "Size (px)", &every(1, 4, 1), &num),
                ],
            ),
            Menu::Sub(
                "Level / Frequency".into(),
                vec![
                    list(LEVEL_CEIL, "Ceiling (dB)", &[-80, -60, -50, -40, -30, -20, -15, -10, -6, -3, -2, -1, 0, 1, 2, 3, 5, 6, 10, 15, 20], &num),
                    list(LEVEL_RANGE, "Range (dB)", &[10, 20, 30, 40, 42, 48, 51, 52, 54, 60, 70, 80, 90, 100, 120], &num),
                    list(LEVEL_GRID, "Grid (dB)", &every(2, 12, 1), &num),
                    pick(FREQ_GRID_TYPE, "Freq. Grid", &["Decade", "Octave"]),
                    pick(BANDS_PER_OCTAVE, "Bands/Octave", &["3", "4", "6"]),
                ],
            ),
            Menu::Sub(tr("Colores", "Colors").into(), colors),
            Menu::Sep,
            Menu::Check(tr("Congelar", "Freeze").into(), self.frozen, Cmd::Freeze),
            Menu::Item(tr("Reiniciar\tDoble clic", "Reset\tDouble click").into(), Cmd::Reset),
            Menu::Item(tr("Cerrar el analizador\tN", "Close the analyzer\tN").into(), Cmd::Close),
        ]
    }
}

fn freq_text(v: f64) -> String {
    if v < 1000.0 { format!("{v:.0}") } else { format!("{}k", v / 1000.0) }
}

// ------------------------------------------------------------ trazos suavizados

/// El color AARRGGBB sobre `under`.
fn over(under: u32, argb: i32) -> u32 {
    blend(under, argb as u32 & 0xFFFFFF, argb as u32 >> 24)
}

/// Rectángulo con bordes en fracciones de px.
fn rect(t: &mut Target, x0: f32, y0: f32, x1: f32, y1: f32, argb: i32) {
    let c = t.clip;
    let (x0, x1) = (x0.max(c.0 as f32), x1.min(c.2 as f32));
    let (y0, y1) = (y0.max(c.1 as f32), y1.min(c.3 as f32));
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let (rgb, a) = (argb as u32 & 0xFFFFFF, (argb as u32 >> 24) as f32);
    let part = |p: usize, a: f32, b: f32| (b.min(p as f32 + 1.0) - a.max(p as f32)).max(0.0);
    for y in y0 as usize..y1.ceil() as usize {
        let cy = part(y, y0, y1) * a;
        for x in x0 as usize..x1.ceil() as usize {
            let d = &mut t.px[y * t.w + x];
            *d = blend(*d, rgb, (cy * part(x, x0, x1)).round() as u32);
        }
    }
}

/// sp::CardinalSpline<16, 50> (curves.h): 16 tramos por segmento, tensión 50 %.
fn spline(p: &[(f32, f32)]) -> Vec<(f32, f32)> {
    const N: usize = 16;
    let t = 0.5;
    let at = |i: isize| p[i.clamp(0, p.len() as isize - 1) as usize];
    let mut out = Vec::with_capacity((p.len() - 1) * N + 1);
    for seg in 0..p.len() as isize - 1 {
        let q = [at(seg - 1), at(seg), at(seg + 1), at(seg + 2)];
        for i in 0..N {
            let s1 = i as f32 / N as f32;
            let (s2, s3) = (s1 * s1, s1 * s1 * s1);
            let k = [
                -s3 * t + 2.0 * (s2 * t) - s1 * t,
                s3 * (2.0 - t) - s2 * (3.0 - t) + 1.0,
                -s3 * (2.0 - t) + s2 * (3.0 - 2.0 * t) + s1 * t,
                s3 * t - s2 * t,
            ];
            let sum = |f: fn(&(f32, f32)) -> f32| q.iter().zip(k).map(|(p, k)| f(p) * k).sum();
            out.push((sum(|p| p.0), sum(|p| p.1)));
        }
    }
    out.push(p[p.len() - 1]);
    out
}

/// Curva de izquierda a derecha, de grosor `width`. Con `filled`, además rellena hasta abajo a media opacidad.
/// El trazo es la unión de los círculos a lo largo de la curva: en cada columna, un solo intervalo.
fn stroke(t: &mut Target, p: &[(f32, f32)], width: f32, argb: i32, filled: bool) {
    const SUB: i32 = 4; // muestras por px, a lo ancho
    let c = t.clip;
    let r = width / 2.0;
    let reach = (r * SUB as f32).ceil() as i32;
    let argb = if filled { (argb as u32 & 0xFFFFFF | (argb as u32 >> 25) << 24) as i32 } else { argb };
    let (rgb, alpha) = (argb as u32 & 0xFFFFFF, (argb as u32 >> 24) as f32);
    // Altura de la curva en cada muestra
    let first = c.0 * SUB - reach;
    let mut j = 0;
    let ys: Vec<f32> = (first..c.2 * SUB + reach + 1)
        .map(|i| {
            let x = (i as f32 + 0.5) / SUB as f32;
            while j + 2 < p.len() && p[j + 1].0 < x {
                j += 1;
            }
            let (a, b) = (p[j], p[j + 1]);
            a.1 + (b.1 - a.1) * ((x - a.0) / (b.0 - a.0)).clamp(0.0, 1.0)
        })
        .collect();
    let arc: Vec<f32> = (-reach..=reach).map(|d| (r * r - (d as f32 / SUB as f32).powi(2)).max(0.0).sqrt()).collect();
    let (top, bottom) = (c.1 as f32, c.3 as f32);
    let mut cover = vec![[0f32; 2]; (c.3 - c.1).max(0) as usize];
    for x in c.0..c.2 {
        cover.fill([0.0; 2]);
        let mut add = |which: usize, a: f32, b: f32| {
            let (a, b) = (a.max(top) - top, b.min(bottom) - top);
            if a < b {
                for y in a as usize..(b.ceil() as usize).min((bottom - top) as usize) {
                    cover[y][which] += (b.min(y as f32 + 1.0) - a.max(y as f32)) / SUB as f32;
                }
            }
        };
        for i in 0..SUB {
            let at = (x * SUB + i - first) as usize;
            let near = &ys[at - reach as usize..=at + reach as usize];
            let lo = near.iter().zip(&arc).map(|(y, a)| y - a).fold(f32::MAX, f32::min);
            let hi = near.iter().zip(&arc).map(|(y, a)| y + a).fold(f32::MIN, f32::max);
            add(0, lo, hi);
            if filled {
                add(1, ys[at] - r, bottom);
            }
        }
        for (y, v) in cover.iter().enumerate() {
            let d = &mut t.px[(c.1 as usize + y) * t.w + x as usize];
            for v in [v[1], v[0]] {
                if v > 0.0 {
                    *d = blend(*d, rgb, (v.min(1.0) * alpha).round() as u32);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_every_preset_at_every_size() {
        let mut text = Text::default();
        let tone: Vec<[f32; 2]> = (0..48000).map(|i| [(i as f32 * 0.13).sin(); 2]).collect();
        for (_, p) in PRESETS.iter().copied().chain([("Default", default_preset())]) {
            for scale in [1, 2, 6] {
                let mut a = Analyzer::new(&[]);
                a.load(&p);
                for c in tone.chunks(4608) {
                    a.pending.extend_from_slice(c);
                    a.advance(96.0, 48000, true);
                }
                let (w, h) = (275 * scale, 116 * scale);
                assert!(a.render(&mut text, w, h, Some((w as f32 / 2.0, h as f32 / 2.0))));
                assert!(!a.render(&mut text, w, h, Some((w as f32 / 2.0, h as f32 / 2.0)))); // nada cambió
                let mid = a.image.iter().zip(&a.back).filter(|(a, b)| a != b).count();
                assert!(mid > w * h / 100, "{mid}");
            }
        }
    }

    #[test]
    fn meters_come_to_rest() {
        let mut a = Analyzer::new(&[]);
        a.pending = vec![[0.5, -0.5]; 4800];
        a.advance(96.0, 48000, true);
        assert!(std::mem::take(&mut a.dirty));
        (0..200).for_each(|_| a.advance(96.0, 48000, false));
        a.dirty = false;
        a.advance(96.0, 48000, false);
        assert!(!a.dirty);
    }

    #[test]
    fn strokes_have_their_thickness() {
        let mut px = vec![0u32; 100 * 100];
        let mut t = Target { px: &mut px, w: 100, clip: (0, 0, 100, 100) };
        stroke(&mut t, &[(-5.0, 20.5), (50.0, 20.5), (105.0, 20.5)], 3.0, 0xFFFFFFFFu32 as i32, false);
        rect(&mut t, 10.5, 60.0, 12.0, 61.5, 0xFFFFFFFFu32 as i32);
        let column: Vec<u32> = (17..24).map(|y| px[y * 100 + 30] & 0xFF).collect();
        assert_eq!(column, [0, 0, 255, 255, 255, 0, 0]);
        assert_eq!([(10, 60), (11, 60), (11, 61), (10, 61), (12, 60)].map(|(x, y)| px[y * 100 + x] & 0xFF), [128, 255, 128, 64, 0]);
    }
}
