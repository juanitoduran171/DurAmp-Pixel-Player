//! Dibujo de las tres partes (principal, EQ y lista) a escala 1 y qué hay bajo el puntero.
//! Traducción de SkinView, EqView y PlaylistFrame: mismas hojas, recortes y zonas.

use crate::audio::Info;
use crate::eq::{EqSettings, BANDS, MAX_DB};
use crate::skin::{draw_ink, draw_text, Clip, Gen, Sheet, Skin, GEN_LETTERS};
use crate::tr;
use crate::vis;

pub const W: i32 = 275;
pub const PANEL: i32 = 116;
/// Alto de la franja de pestañas, debajo de la lista
pub const STRIP: i32 = 16;
pub const LIST_TOP: i32 = 20;
pub const LIST_BOTTOM: i32 = 38;
pub const LIST_LEFT: i32 = 12;
pub const LIST_RIGHT: i32 = 20;
/// Carátula en su panel: x, y, lado
pub const ART: (i32, i32, i32) = (14, 22, 78);
/// Letra en su panel (el ancho depende del marco)
pub const LYRICS_X: i32 = 98;
pub const LYRICS_Y: i32 = 22;
pub const LYRICS_H: i32 = 78;
const LYRICS_BOTTOM: i32 = 14;
const GEN_LEFT: i32 = 11;
const GEN_RIGHT: i32 = 8;
const HANDLE_H: i32 = 18;
const SLIDER_Y: i32 = 38;
const SLIDER_H: i32 = 63;
const THUMB: i32 = 11;
const PREAMP_X: i32 = 21;
const BAND_X: i32 = 78;
const BAND_STEP: i32 = 18;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Stop,
    Play,
    Pause,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    // Principal
    Prev, Play, Pause, Stop, Next, Eject, Shuffle, Repeat, Eq, Pl, Pos, Vol, Bal, Time, Vis, Options, Minimize, Close,
    /// Zona libre: arrastra la ventana
    Drag,
    // Ecualizador (None = preamp)
    EqClose, EqOn, EqPresets, Slider(Option<usize>),
    Analyzer,
    // Carátula y letra
    LyricsClose, Lyrics,
    // Lista
    PlClose, Add, Rem, Sel, Misc, List, Scroll, Rows, Resize, Strip,
}

/// Lo que va entre la ventana principal y la lista.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Middle {
    None,
    Eq,
    Lyrics,
    Analyzer,
}

/// Qué partes se ven y dónde empieza cada una.
#[derive(Clone, Copy, PartialEq)]
pub struct Layout {
    pub middle: Middle,
    pub list: Option<i32>, // alto
}

impl Layout {
    pub fn list_y(&self) -> i32 {
        PANEL + if self.middle == Middle::None { 0 } else { PANEL }
    }
    pub fn height(&self) -> i32 {
        self.list_y() + self.list.map_or(0, |h| h + STRIP)
    }
    /// Zona de las filas: x0, y0, x1, y1
    pub fn rows(&self) -> Option<Clip> {
        let y = self.list_y();
        self.list.map(|h| (LIST_LEFT, y + LIST_TOP, W - LIST_RIGHT, y + h - LIST_BOTTOM))
    }
}

pub struct Scene<'a> {
    pub skin: &'a Skin,
    pub layout: Layout,
    pub focused: bool,
    pub mode: Mode,
    pub pos_ms: u64,
    pub dur_ms: u64,
    pub blink: bool, // en pausa, el tiempo parpadea
    pub remaining: bool,
    pub title: &'a str,
    pub marquee: i32,
    pub info: Option<Info>,
    pub kbps: u32,
    pub volume: f32,
    pub eq: &'a EqSettings,
    pub shuffle: bool,
    pub repeat: bool,
    pub pressed: Option<Hit>,
    /// Repetición A-B, en fracción de la canción
    pub ab: Option<(f32, Option<f32>)>,
    pub seek: Option<f32>, // mientras se arrastra la barra
    pub vis: Option<&'a Sheet>,
    pub totals: &'a str,
    pub scroll: f32,
}

/// Dibuja en `c` y devuelve falso si la hoja no existe o el recorte no cabe.
#[allow(clippy::too_many_arguments)]
fn put(c: &mut Sheet, s: &Skin, sheet: &str, sx: i32, sy: i32, w: i32, h: i32, x: i32, y: i32) -> bool {
    s.sheet(sheet).is_some_and(|b| c.blit(b, sx, sy, w, h, x, y, None))
}

pub fn draw(c: &mut Sheet, v: &Scene) {
    draw_main(c, v);
    match v.layout.middle {
        Middle::Eq => draw_eq(c, v, PANEL),
        Middle::Lyrics => draw_lyrics(c, v, PANEL),
        Middle::Analyzer => c.fill(0, PANEL, W, PANEL, 0),
        Middle::None => {}
    }
    if let Some(h) = v.layout.list {
        draw_list(c, v, v.layout.list_y(), h);
    }
}

fn draw_main(c: &mut Sheet, v: &Scene) {
    let s = v.skin;
    let down = |h| v.pressed == Some(h);
    let st = |h| if down(h) { 9 } else { 0 };
    c.fill(0, 0, W, PANEL, 0);
    put(c, s, "main", 0, 0, 275, 116, 0, 0);
    put(c, s, "titlebar", 27, if v.focused { 0 } else { 15 }, 275, 14, 0, 0);
    put(c, s, "titlebar", 0, st(Hit::Options), 9, 9, 6, 3);
    put(c, s, "titlebar", 9, st(Hit::Minimize), 9, 9, 244, 3);
    put(c, s, "titlebar", 0, 18, 9, 9, 254, 3);
    put(c, s, "titlebar", 18, st(Hit::Close), 9, 9, 264, 3);
    put(c, s, "titlebar", 304, 0, 8, 43, 10, 22);
    if let Some(b) = v.vis {
        c.blit(b, 0, 0, vis::W as i32, vis::H as i32, 24, 43, None);
    }

    match v.mode {
        Mode::Play => {
            put(c, s, "playpaus", 36, 0, 3, 9, 24, 28);
            put(c, s, "playpaus", 0, 0, 9, 9, 26, 28);
        }
        m => {
            put(c, s, "playpaus", if m == Mode::Pause { 9 } else { 18 }, 0, 9, 9, 26, 28);
        }
    }
    if v.mode != Mode::Stop && !v.blink {
        draw_time(c, v);
    }

    // Título
    let clip = Some((111, 27, 265, 33));
    let w = v.title.chars().count() as i32 * 5;
    if w <= 154 {
        draw_text(c, s, v.title, 111, 27, clip);
    } else {
        let full = format!("{}  ***  ", v.title);
        let lap = w + 35;
        let o = v.marquee.rem_euclid(lap);
        draw_text(c, s, &full, 111 - o, 27, clip);
        draw_text(c, s, &full, 111 - o + lap, 27, clip);
    }

    // kbps, kHz, mono/estéreo
    let info = v.info.filter(|i| i.rate > 0 && v.mode != Mode::Stop);
    if info.is_some() {
        if v.kbps > 0 {
            let k = v.kbps.min(9999).to_string();
            if k.len() <= 3 {
                draw_text(c, s, &k, 111 + (3 - k.len() as i32) * 5, 43, None);
            } else {
                // Sin pérdida: 4 cifras, ocupando el recuadro entero (el clásico solo previó 3)
                draw_text(c, s, &k, 108, 43, Some((108, 40, 127, 52)));
            }
        }
        let k = ((info.unwrap().rate + 500) / 1000).min(99).to_string();
        draw_text(c, s, &k, 156 + (2 - k.len() as i32) * 5, 43, None);
    }
    let ch = info.map_or(0, |i| i.channels);
    put(c, s, "monoster", 29, if ch == 1 { 0 } else { 12 }, 27, 12, 212, 41);
    put(c, s, "monoster", 0, if ch >= 2 { 0 } else { 12 }, 29, 12, 239, 41);

    // Volumen y balance (un skin sin balance.bmp usa su volume.bmp, como el original)
    put(c, s, "volume", 0, (v.volume * 27.0).round() as i32 * 15, 68, 13, 107, 57);
    put(c, s, "volume", if down(Hit::Vol) { 0 } else { 15 }, 422, 14, 11, 107 + (v.volume * 54.0).round() as i32, 58);
    let bal = v.eq.balance();
    let sheet = if s.own("balance").is_none() && s.own("volume").is_some() { "volume" } else { "balance" };
    put(c, s, sheet, 9, (bal.abs() * 27.0).round() as i32 * 15, 38, 13, 177, 57);
    put(c, s, sheet, if down(Hit::Bal) { 0 } else { 15 }, 422, 14, 11, 177 + ((bal + 1.0) * 12.0).round() as i32, 58);

    for (hit, on, sx, px, x) in [(Hit::Eq, v.layout.middle == Middle::Eq, 0, 46, 219), (Hit::Pl, v.layout.list.is_some(), 23, 69, 242)] {
        put(c, s, "shufrep", if down(hit) { px } else { sx }, if on { 73 } else { 61 }, 23, 12, x, 58);
    }

    put(c, s, "posbar", 0, 0, 248, 10, 16, 72);
    if v.mode != Mode::Stop && v.dur_ms > 0 {
        let f = v.seek.unwrap_or((v.pos_ms as f32 / v.dur_ms as f32).min(1.0));
        put(c, s, "posbar", if v.seek.is_some() { 278 } else { 248 }, 0, 29, 10, 16 + (f * 219.0).round() as i32, 72);
        let (a, b) = v.ab.map_or((None, None), |ab| (Some(ab.0), ab.1));
        for (f, dir) in [(a, 1), (b, -1)] {
            let Some(f) = f else { continue };
            // Corchetes: [ en A y ] en B
            let x = 30 + (f.min(1.0) * 219.0).round() as i32;
            c.fill(x, 72, 1, 10, s.current);
            c.fill(x + dir, 72, 1, 1, s.current);
            c.fill(x + dir, 81, 1, 1, s.current);
        }
    }

    for (hit, sx, w, h, x, y) in [
        (Hit::Prev, 0, 23, 18, 16, 88),
        (Hit::Play, 23, 23, 18, 39, 88),
        (Hit::Pause, 46, 23, 18, 62, 88),
        (Hit::Stop, 69, 23, 18, 85, 88),
        (Hit::Next, 92, 22, 18, 108, 88),
        (Hit::Eject, 114, 22, 16, 136, 89),
    ] {
        put(c, s, "cbuttons", sx, if down(hit) { h } else { 0 }, w, h, x, y);
    }
    let state = |on: bool, hit| on as i32 * 30 + down(hit) as i32 * 15;
    put(c, s, "shufrep", 28, state(v.shuffle, Hit::Shuffle), 47, 15, 164, 89);
    put(c, s, "shufrep", 0, state(v.repeat, Hit::Repeat), 28, 15, 210, 89);
}

fn draw_time(c: &mut Sheet, v: &Scene) {
    let s = v.skin;
    let rem = v.remaining && v.dur_ms > 0;
    let secs = if rem { v.dur_ms.saturating_sub(v.pos_ms) } else { v.pos_ms } as i32 / 1000;
    let (m, sec) = (secs / 60 % 100, secs % 60);
    let sheet = if s.own("nums_ex").is_some() { "nums_ex" } else { "numbers" };
    for (d, x) in [(m / 10, 48), (m % 10, 60), (sec / 10, 78), (sec % 10, 90)] {
        put(c, s, sheet, d * 9, 0, 9, 13, x, 26);
    }
    if rem && !(sheet == "nums_ex" && put(c, s, sheet, 99, 0, 9, 13, 36, 26)) {
        put(c, s, "numbers", 20, 6, 5, 1, 38, 32);
    }
}

/// dB → 0..1 (1 = +12 dB, arriba)
fn frac(db: f32) -> f32 {
    ((db + MAX_DB) / (2.0 * MAX_DB)).clamp(0.0, 1.0)
}

fn draw_eq(c: &mut Sheet, v: &Scene, y0: i32) {
    let Some(b) = v.skin.sheet_min("eqmain", 275, 294) else { return };
    let down = |h| v.pressed == Some(h);
    let mut p = |sx, sy, w, h, x, y| c.blit(b, sx, sy, w, h, x, y0 + y, None);
    p(0, 0, 275, 116, 0, 0);
    p(0, if v.focused { 134 } else { 149 }, 275, 14, 0, 0);
    p(0, if down(Hit::EqClose) { 125 } else { 116 }, 9, 9, 264, 3);
    let sx = match (v.eq.enabled(), down(Hit::EqOn)) {
        (true, true) => 187,
        (true, false) => 69,
        (false, true) => 128,
        (false, false) => 10,
    };
    p(sx, 119, 26, 12, 14, 18);
    p(36, 119, 32, 12, 40, 18);
    p(224, if down(Hit::EqPresets) { 176 } else { 164 }, 44, 12, 217, 18);
    let bands: Vec<f32> = (0..BANDS).map(|i| frac(v.eq.gain(i))).collect();
    let pre = frac(v.eq.preamp());
    for i in 0..=BANDS {
        let which = i.checked_sub(1);
        let (x, f) = which.map_or((PREAMP_X, pre), |i| (BAND_X + i as i32 * BAND_STEP, bands[i]));
        let n = (f * 27.0).round() as i32;
        p(13 + (n % 14) * 15, 164 + (n / 14) * 65, 14, SLIDER_H, x, SLIDER_Y);
        let ty = SLIDER_Y + ((1.0 - f) * (SLIDER_H - THUMB) as f32).round() as i32;
        p(0, if down(Hit::Slider(which)) { 176 } else { 164 }, THUMB, THUMB, x + 1, ty);
    }

    // Curva en el recuadro de 113×19, con los colores de la columna 115 del skin
    let (gx, gy) = (86, 17);
    p(0, 294, 113, 19, gx, gy);
    p(0, 314, 113, 1, gx, gy + ((1.0 - pre) * 18.0).round() as i32);
    if b.h < 313 {
        return;
    }
    let mut prev = None;
    for x in 0..113 {
        let t = x as f32 / 112.0 * 9.0;
        let i = (t as usize).min(8);
        let u = t - i as f32;
        let (p0, p1, p2, p3) = (bands[i.saturating_sub(1)], bands[i], bands[i + 1], bands[(i + 2).min(9)]);
        let val = 0.5
            * (2.0 * p1
                + (p2 - p0) * u
                + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * u * u
                + (3.0 * p1 - p0 - 3.0 * p2 + p3) * u * u * u); // Catmull-Rom
        let y = ((1.0 - val) * 18.0).round().clamp(0.0, 18.0) as i32;
        let q = prev.unwrap_or(y);
        for yy in q.min(y)..=q.max(y) {
            c.fill(gx + x, y0 + gy + yy, 1, 1, b.px[(294 + yy) as usize * b.w + 115]);
        }
        prev = Some(y);
    }
}

/// Ancho de la letra: el borde derecho de gen.bmp es más delgado.
pub fn lyrics_w(s: &Skin) -> i32 {
    if s.gen.is_some() { W - GEN_RIGHT - 3 - LYRICS_X } else { 154 }
}

/// Solo el marco y los fondos; el contenido lo dibuja `panel` a la resolución de la ventana.
fn draw_lyrics(c: &mut Sheet, v: &Scene, y0: i32) {
    let s = v.skin;
    c.fill(0, y0, W, PANEL, s.panel.bg);
    if let (Some(g), Some(b)) = (&s.gen, s.own("gen")) {
        draw_gen_frame(c, v, y0, g, b);
        c.fill(GEN_LEFT, y0 + 20, W - GEN_RIGHT - GEN_LEFT, PANEL - 20 - LYRICS_BOTTOM, s.panel.art_bg);
        c.fill(LYRICS_X - 2, y0 + LYRICS_Y - 1, lyrics_w(s) + 3, LYRICS_H + 2, s.panel.bg);
        return;
    }
    // Marco de la lista, sin sus botones
    let Some(b) = s.sheet_min("pledit", 280, 110) else { return };
    let (ty, end) = (if v.focused { 0 } else { 21 }, y0 + PANEL);
    for x in (25..W - 25).step_by(25) {
        c.blit(b, 127, ty, 25, LIST_TOP, x, y0, Some((25, y0, W - 25, end)));
    }
    c.blit(b, 0, ty, 25, LIST_TOP, 0, y0, None);
    c.blit(b, 153, ty, 25, LIST_TOP, W - 25, y0, None);
    if v.pressed == Some(Hit::LyricsClose) {
        c.blit(b, 52, 42, 9, 9, W - 11, y0 + 3, None);
    }
    // El rótulo PLAYLIST tiene un fondo liso en el medio: se estira y encima va el título
    let at = |x: i32, y: i32| b.px[(ty + y) as usize * b.w + x as usize];
    let plain = |x: &i32| at(*x, 6) == at(*x, 2);
    let (l, r) = match ((26..76).find(plain), (77..126).rev().find(plain)) {
        (Some(l), Some(r)) => (l, r),
        _ => (76, 76),
    };
    let ink = (l..=r).flat_map(|x| (4..12).map(move |y| at(x, y))).max_by_key(|p| (p >> 16 & 0xFF) + (p >> 8 & 0xFF) + (p & 0xFF));
    let title = tr("CARÁTULA Y LETRA", "COVER & LYRICS");
    let mid = title.chars().count() as i32 * 5 + 5;
    let x0 = (W - mid) / 2;
    c.blit(b, 26, ty, l - 26, LIST_TOP, x0 - (l - 26), y0, None);
    for x in x0..x0 + mid {
        c.blit(b, l, ty, 1, LIST_TOP, x, y0, None);
    }
    c.blit(b, r + 1, ty, 125 - r, LIST_TOP, x0 + mid, y0, None);
    draw_ink(c, s, title, x0 + 3, y0 + 4, ink.unwrap_or(s.normal));

    let bottom = end - LYRICS_BOTTOM;
    for y in (y0 + LIST_TOP..bottom).step_by(29) {
        let clip = Some((0, y0, W, bottom));
        c.blit(b, 0, 42, LIST_LEFT, 29, 0, y, clip);
        c.blit(b, 31, 42, LIST_RIGHT, 29, W - LIST_RIGHT, y, clip);
    }
    for x in (LIST_LEFT..W - LIST_RIGHT).step_by(25) {
        c.blit(b, 179, LIST_BOTTOM - LYRICS_BOTTOM, 25, LYRICS_BOTTOM, x, bottom, Some((0, y0, W - LIST_RIGHT, end)));
    }
    c.blit(b, 0, 72 + LIST_BOTTOM - LYRICS_BOTTOM, 12, LYRICS_BOTTOM, 0, bottom, None);
    c.blit(b, 256, 72 + LIST_BOTTOM - LYRICS_BOTTOM, 20, LYRICS_BOTTOM, W - 20, bottom, None);
}

/// Marco de las ventanas de Winamp 5: piezas de 25×20 arriba, lados de 11 y 8 px, 14 px abajo.
fn draw_gen_frame(c: &mut Sheet, v: &Scene, y0: i32, g: &Gen, b: &Sheet) {
    let title = tr("CARATULA Y LETRA", "COVER AND LYRICS");
    let letter = |ch: char| ch.is_ascii_uppercase().then(|| g.letters[ch as usize - 'A' as usize]);
    let tw = title.chars().map(|ch| letter(ch).map_or(3, |l| l.1) + 1).sum::<i32>() - 1;
    let (ty, end) = (if v.focused { 0 } else { 21 }, y0 + PANEL);
    let cw = tw + 6;
    let cx = (W - cw) / 2;
    for (sx, from, to) in [(104, 25, cx - 25), (104, cx + cw + 25, W - 25), (52, cx, cx + cw)] {
        for x in (from..to).step_by(25) {
            c.blit(b, sx, ty, 25, 20, x, y0, Some((from, y0, to, end)));
        }
    }
    for (sx, x) in [(26, cx - 25), (78, cx + cw), (0, 0), (130, W - 25)] {
        c.blit(b, sx, ty, 25, 20, x, y0, None);
    }
    if v.pressed == Some(Hit::LyricsClose) {
        c.blit(b, 148, 42, 9, 9, W - 11, y0 + 3, None);
    }
    let ly = if v.focused || (b.h as i32) < GEN_LETTERS + 15 { GEN_LETTERS } else { GEN_LETTERS + 8 };
    let mut x = cx + 3;
    for ch in title.chars() {
        if let Some((sx, w)) = letter(ch) {
            c.blit(b, sx, ly, w, 7, x, y0 + 4, None);
            x += w + 1;
        } else {
            x += 4;
        }
    }
    let side = end - LYRICS_BOTTOM - 24;
    for y in (y0 + 20..side).step_by(29) {
        c.blit(b, 127, 42, GEN_LEFT, 29, 0, y, Some((0, y0, W, side)));
        c.blit(b, 139, 42, GEN_RIGHT, 29, W - GEN_RIGHT, y, Some((0, y0, W, side)));
    }
    c.blit(b, 158, 42, GEN_LEFT, 24, 0, side, None);
    c.blit(b, 170, 42, GEN_RIGHT, 24, W - GEN_RIGHT, side, None);
    let bottom = end - LYRICS_BOTTOM;
    c.blit(b, 127, 72, 25, LYRICS_BOTTOM, 125, bottom, None);
    c.blit(b, 0, 42, 125, LYRICS_BOTTOM, 0, bottom, None);
    c.blit(b, 0, 57, 125, LYRICS_BOTTOM, W - 125, bottom, None);
}

fn draw_list(c: &mut Sheet, v: &Scene, y0: i32, h: i32) {
    let Some(b) = v.skin.sheet_min("pledit", 280, 110) else { return };
    c.fill(0, y0, W, h + STRIP, v.skin.normal_bg);
    let (end, ty) = (y0 + h, if v.focused { 0 } else { 21 });
    let title_x = (W - 100) / 2;
    for (from, to) in [(25, title_x), (title_x + 100, W - 25)] {
        for x in (from..to).step_by(25) {
            c.blit(b, 127, ty, 25, LIST_TOP, x, y0, Some((from, y0, to, end)));
        }
    }
    c.blit(b, 0, ty, 25, LIST_TOP, 0, y0, None);
    c.blit(b, 26, ty, 100, LIST_TOP, title_x, y0, None);
    c.blit(b, 153, ty, 25, LIST_TOP, W - 25, y0, None);
    if v.pressed == Some(Hit::PlClose) {
        c.blit(b, 52, 42, 9, 9, W - 11, y0 + 3, None);
    }
    let sides = Some((0, y0 + LIST_TOP, W, end - LIST_BOTTOM));
    for y in (y0 + LIST_TOP..end - LIST_BOTTOM).step_by(29) {
        c.blit(b, 0, 42, LIST_LEFT, 29, 0, y, sides);
        c.blit(b, 31, 42, LIST_RIGHT, 29, W - LIST_RIGHT, y, sides);
    }
    let by = end - LIST_BOTTOM;
    c.blit(b, 0, 72, 125, LIST_BOTTOM, 0, by, None);
    c.blit(b, 126, 72, 150, LIST_BOTTOM, W - 150, by, None);
    let track = h - LIST_TOP - LIST_BOTTOM - HANDLE_H;
    let sx = if v.pressed == Some(Hit::Scroll) { 61 } else { 52 };
    c.blit(b, sx, 53, 8, HANDLE_H, W - 15, y0 + LIST_TOP + (v.scroll * track as f32).round() as i32, None);

    let bx = W - 150;
    let n = v.totals.chars().count();
    let t: String = v.totals.chars().skip(n.saturating_sub(18)).collect();
    draw_text(c, v.skin, &t, bx + 7, by + 10, None);
    if v.mode != Mode::Stop {
        let s = v.pos_ms / 1000;
        draw_text(c, v.skin, &format!("{:>2}:{:02}", (s / 60).min(99), s % 60), bx + 66, by + 23, None);
    }
}

// ---------------------------------------------------------------- zonas

type Zone = (Hit, i32, i32, i32, i32);

fn find(zones: &[Zone], x: i32, y: i32) -> Option<Hit> {
    zones.iter().find(|z| x >= z.1 && x < z.1 + z.3 && y >= z.2 && y < z.2 + z.4).map(|z| z.0)
}

pub fn hit(l: Layout, x: i32, y: i32) -> Option<Hit> {
    if x < 0 || y < 0 || x >= W || y >= l.height() {
        return None;
    }
    if y < PANEL {
        const Z: [Zone; 18] = [
            (Hit::Prev, 16, 88, 23, 18),
            (Hit::Play, 39, 88, 23, 18),
            (Hit::Pause, 62, 88, 23, 18),
            (Hit::Stop, 85, 88, 23, 18),
            (Hit::Next, 108, 88, 22, 18),
            (Hit::Eject, 136, 88, 22, 18),
            (Hit::Shuffle, 164, 88, 47, 17),
            (Hit::Repeat, 211, 88, 28, 17),
            (Hit::Eq, 219, 56, 23, 14),
            (Hit::Pl, 242, 56, 23, 14),
            (Hit::Pos, 16, 71, 248, 12),
            (Hit::Vol, 105, 56, 72, 15),
            (Hit::Bal, 177, 56, 40, 15),
            (Hit::Time, 36, 24, 66, 17),
            (Hit::Vis, 22, 42, 80, 20),
            (Hit::Options, 4, 0, 13, 14),
            (Hit::Minimize, 242, 0, 12, 14),
            (Hit::Close, 263, 0, 12, 14),
        ];
        return find(&Z, x, y).or(Some(Hit::Drag));
    }
    if y < l.list_y() {
        let y = y - PANEL;
        if l.middle == Middle::Analyzer {
            return Some(Hit::Analyzer);
        }
        if l.middle == Middle::Lyrics {
            let text = x >= LYRICS_X - 2 && x < W - LIST_RIGHT && (LYRICS_Y..LYRICS_Y + LYRICS_H).contains(&y);
            return Some(if x >= W - 13 && y < 14 { Hit::LyricsClose } else if text { Hit::Lyrics } else { Hit::Drag });
        }
        if (SLIDER_Y - 3..SLIDER_Y + SLIDER_H + 3).contains(&y) {
            if (PREAMP_X - 2..PREAMP_X + 16).contains(&x) {
                return Some(Hit::Slider(None));
            }
            let i = (x - BAND_X + 2).div_euclid(BAND_STEP);
            if (0..BANDS as i32).contains(&i) {
                return Some(Hit::Slider(Some(i as usize)));
            }
        }
        const Z: [Zone; 3] = [(Hit::EqClose, 262, 0, 13, 14), (Hit::EqOn, 14, 18, 26, 12), (Hit::EqPresets, 217, 18, 44, 12)];
        return find(&Z, x, y).or(Some(Hit::Drag));
    }
    let (y, h) = (y - l.list_y(), l.list?);
    if y < LIST_TOP {
        return Some(if x >= W - 13 && y < 14 { Hit::PlClose } else { Hit::Drag });
    }
    if y < h - LIST_BOTTOM {
        return match x {
            _ if x < LIST_LEFT => Some(Hit::Drag),
            _ if x >= W - LIST_RIGHT => Some(Hit::Scroll),
            _ => Some(Hit::Rows),
        };
    }
    if y >= h {
        return Some(Hit::Strip);
    }
    let y = y - (h - LIST_BOTTOM);
    const R: i32 = W - 150;
    const Z: [Zone; 12] = [
        (Hit::Add, 11, 6, 26, 22),
        (Hit::Rem, 40, 6, 26, 22),
        (Hit::Sel, 69, 6, 26, 22),
        (Hit::Misc, 98, 6, 26, 22),
        (Hit::List, R + 102, 6, 26, 22),
        (Hit::Prev, R + 4, 20, 10, 14),
        (Hit::Play, R + 14, 20, 10, 14),
        (Hit::Pause, R + 24, 20, 9, 14),
        (Hit::Stop, R + 33, 20, 9, 14),
        (Hit::Next, R + 42, 20, 9, 14),
        (Hit::Eject, R + 51, 20, 10, 14),
        (Hit::Resize, W - 20, 18, 20, 20),
    ];
    find(&Z, x, y).or(Some(Hit::Drag))
}

// ---------------------------------------------------------------- valor de cada control según el puntero

pub fn pos_at(x: f32) -> f32 {
    ((x - 16.0 - 14.5) / 219.0).clamp(0.0, 1.0)
}
pub fn vol_at(x: f32) -> f32 {
    ((x - 107.0 - 7.0) / 54.0).clamp(0.0, 1.0)
}
/// -1..1; cerca del centro se pega al centro.
pub fn bal_at(x: f32) -> f32 {
    let b = ((x - 177.0 - 7.0) / 24.0).clamp(0.0, 1.0) * 2.0 - 1.0;
    if b.abs() < 0.12 { 0.0 } else { b }
}
/// De medio en medio dB, pegándose a 0. `y` es relativa al panel del EQ.
pub fn db_at(y: f32) -> f32 {
    let f = 1.0 - (y - SLIDER_Y as f32 - THUMB as f32 / 2.0) / (SLIDER_H - THUMB) as f32;
    let db = (f.clamp(0.0, 1.0) * 2.0 - 1.0) * MAX_DB;
    if db.abs() < 0.8 { 0.0 } else { (db * 2.0).round() / 2.0 }
}
/// 0..1 en la barra de desplazamiento. `y` es relativa al panel de la lista.
pub fn scroll_at(y: f32, h: i32) -> f32 {
    let top = LIST_TOP as f32 + HANDLE_H as f32 / 2.0;
    let len = (h - LIST_TOP - LIST_BOTTOM - HANDLE_H) as f32;
    if len <= 0.0 { 0.0 } else { ((y - top) / len).clamp(0.0, 1.0) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zones() {
        let l = Layout { middle: Middle::Eq, list: Some(232) };
        assert_eq!(l.height(), 464 + STRIP);
        assert_eq!(hit(l, 45, 95), Some(Hit::Play));
        assert_eq!(hit(l, 85, 116 + 60), Some(Hit::Slider(Some(0))));
        assert_eq!(hit(l, 247, 116 + 60), Some(Hit::Slider(Some(9))));
        assert_eq!(hit(l, 100, 300), Some(Hit::Rows));
        assert_eq!(hit(l, 270, 460), Some(Hit::Resize));
        assert_eq!(hit(l, 270, 464), Some(Hit::Strip));
        assert_eq!(hit(l, 270, 480), None);
        assert_eq!(hit(Layout { middle: Middle::None, list: None }, 100, 116), None);
        let l = Layout { middle: Middle::Lyrics, list: None };
        assert_eq!([(150, 116 + 60), (50, 116 + 60), (270, 116 + 5)].map(|p| hit(l, p.0, p.1)), [Some(Hit::Lyrics), Some(Hit::Drag), Some(Hit::LyricsClose)]);
    }

    #[test]
    fn controls_round_trip() {
        assert_eq!((vol_at(0.0), vol_at(141.0), vol_at(300.0)), (0.0, 0.5, 1.0));
        assert_eq!((bal_at(196.0), bal_at(300.0)), (0.0, 1.0));
        assert_eq!((db_at(0.0), db_at(69.5), db_at(200.0)), (12.0, 0.0, -12.0));
    }
}
