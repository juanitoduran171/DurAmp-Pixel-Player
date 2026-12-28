//! Contenido del panel de carátula y letra, a la resolución real de la ventana (el marco lo dibuja `view`).
//! Traducción de LyricsView: resalta la línea que suena y se desplaza sola.

use crate::lyrics::{Found, Lyrics};
use crate::skin::{Sheet, Skin};
use crate::text::{blend, Target, Text};
use crate::tr;
use crate::view::{ART, LYRICS_H, LYRICS_X, LYRICS_Y};
use image::imageops::FilterType;
use image::RgbaImage;
use std::time::{Duration, Instant};

// En px del skin
const SIZE: f32 = 9.4;
const ROW: f32 = 9.6;
const GAP: f32 = 2.2;
const FADE: i32 = 8;
/// La línea se resalta un poco antes: da tiempo de leerla
const LEAD_MS: u64 = 150;
/// Tras mover la letra con la rueda, cuánto tarda en volver a la línea que suena
const HOLD: Duration = Duration::from_secs(4);

struct Line {
    rows: Vec<String>,
    top: f32,
    h: f32,
}

#[derive(Default)]
pub struct Panel {
    pub song: Option<u64>,
    title: String,
    artist: String,
    found: Found,
    loading: bool,

    /// Letra cortada al ancho, para esta escala y ancho
    lines: Vec<Line>,
    fit: (i32, i32),
    art: Option<(i32, RgbaImage)>,

    line: Option<usize>,
    scroll: f32,
    held: Option<Instant>,
    /// Lo último que se dibujó
    seen: Option<(Option<usize>, i32)>,
}

impl Panel {
    /// Otra canción. La carátula anterior se queda hasta que llega la nueva: en un disco no parpadea.
    pub fn set_song(&mut self, uid: Option<u64>) {
        let cover = self.found.cover.take().filter(|_| uid.is_some());
        let art = self.art.take().filter(|_| uid.is_some());
        *self = Panel { song: uid, loading: uid.is_some(), found: Found { cover, ..Found::default() }, art, ..Panel::default() };
    }

    pub fn set_names(&mut self, title: &str, artist: &str) {
        if self.title != title || self.artist != artist {
            (self.title, self.artist) = (title.into(), artist.into());
            self.touch();
        }
    }

    pub fn set_found(&mut self, f: Found) {
        self.found = f;
        self.loading = false;
        self.art = None;
        self.fit = (0, 0);
        self.touch();
    }

    /// Hay que volver a dibujar aunque la letra no se mueva.
    pub fn touch(&mut self) {
        self.seen = None;
    }

    fn lyrics(&self) -> Option<&Lyrics> {
        self.found.lyrics.as_ref()
    }

    pub fn synced(&self) -> bool {
        self.lyrics().is_some_and(|l| l.synced)
    }

    /// Avanza hasta `pos` (None = detenido). Devuelve si hay que dibujar y si sigue en movimiento.
    pub fn tick(&mut self, text: &mut Text, k: i32, width: i32, pos: Option<u64>, dt: f32) -> (bool, bool) {
        if self.fit != (k, width) {
            self.fit = (k, width);
            self.wrap(text);
            self.line = self.current(pos);
            self.scroll = self.target().unwrap_or(0.0);
            self.held = None;
            self.touch();
        }
        self.line = self.current(pos);
        if self.held.is_some_and(|t| t.elapsed() > HOLD) {
            self.held = None;
        }
        let mut moving = false;
        if let (Some(t), None) = (self.target(), self.held) {
            moving = (t - self.scroll).abs() > 0.3;
            self.scroll = if moving { self.scroll + (t - self.scroll) * (dt * 7.0).min(1.0) } else { t };
        }
        let now = Some((self.line, self.scroll.round() as i32));
        (std::mem::replace(&mut self.seen, now) != now, moving)
    }

    fn current(&self, pos: Option<u64>) -> Option<usize> {
        self.lyrics()?.at(pos? + LEAD_MS)
    }

    /// Dónde debe quedar para centrar la línea que suena; None si no está sincronizada.
    fn target(&self) -> Option<f32> {
        self.synced().then(|| self.centered(self.line.unwrap_or(0)))
    }

    fn centered(&self, i: usize) -> f32 {
        self.lines.get(i).map_or(0.0, |l| l.top + l.h / 2.0 - (LYRICS_H * self.fit.0) as f32 / 2.0)
    }

    /// `d` en líneas; positivo hacia abajo.
    pub fn wheel(&mut self, d: f32) {
        let Some(last) = self.lines.last() else { return };
        let k = self.fit.0 as f32;
        let (min, max) = if self.synced() {
            (self.centered(0), self.centered(self.lines.len() - 1))
        } else {
            (0.0, (last.top + last.h + 4.0 * k - LYRICS_H as f32 * k).max(0.0))
        };
        self.scroll = (self.scroll + d * ROW * k).clamp(min, max.max(min));
        self.held = Some(Instant::now());
    }

    /// Momento de la línea en `y` (px del skin, desde el borde del panel).
    pub fn time_at(&self, y: f32) -> Option<u64> {
        let k = self.fit.0 as f32;
        let y = (y - LYRICS_Y as f32) * k + self.scroll;
        let i = self.lines.iter().position(|l| y >= l.top && y < l.top + l.h + GAP * k)?;
        self.lyrics().filter(|l| l.synced).map(|l| l.lines[i].0)
    }

    /// Vuelve a seguir la canción.
    pub fn follow(&mut self) {
        self.held = None;
    }

    fn wrap(&mut self, text: &mut Text) {
        let (k, w) = (self.fit.0 as f32, (self.fit.1 - 4) as f32 * self.fit.0 as f32);
        self.lines.clear();
        let Some(l) = &self.found.lyrics else { return };
        let mut top = 0.0;
        text.bold = l.synced; // se mide en negrita: no cambia al resaltarse
        for (_, s) in &l.lines {
            let rows = text.wrap(if s.is_empty() && l.synced { "♪" } else { s }, SIZE * k, w);
            let h = rows.len() as f32 * ROW * k;
            self.lines.push(Line { rows, top, h });
            top += h + if l.synced { GAP * k } else { 0.0 };
        }
        text.bold = false;
    }

    /// Dibuja con el panel empezando en `y0` (px del skin).
    pub fn draw(&mut self, t: &mut Target, text: &mut Text, skin: &Skin, y0: i32) {
        let ((k, width), c, full) = (self.fit, skin.panel, t.clip);
        self.draw_cover(t, text, skin, y0);
        let r = (LYRICS_X * k, (y0 + LYRICS_Y) * k, (LYRICS_X + width) * k, (y0 + LYRICS_Y + LYRICS_H) * k);
        t.clip = (r.0, r.1.max(full.1), r.2.min(full.2), r.3.min(full.3));
        let x = (r.0 + 2 * k) as f32;
        if self.found.lyrics.is_none() {
            self.draw_info(t, text, skin, x, r.1);
            t.clip = full;
            return;
        }
        let synced = self.synced();
        text.bold = synced;
        for (i, l) in self.lines.iter().enumerate() {
            let color = match self.line {
                _ if !synced => c.normal,
                Some(n) if n == i => c.current,
                n => {
                    let dist = n.map_or(i + 1, |n| n.abs_diff(i)) as u32;
                    blend(c.bg, c.normal, 230u32.saturating_sub(dist * 45).max(90))
                }
            };
            for (n, s) in l.rows.iter().enumerate() {
                let y = r.1 as f32 + l.top + n as f32 * ROW * k as f32 - self.scroll;
                if y < r.3 as f32 && y + ROW * k as f32 > r.1 as f32 {
                    text.draw(t, s, x, (y + (ROW - 2.4) * k as f32).round() as i32, SIZE * k as f32, color);
                }
            }
        }
        text.bold = false;
        // Desvanecido arriba y abajo
        for d in 0..FADE * k {
            let a = 255 - (255 * d / (FADE * k)) as u32;
            for y in [r.1 + d, r.3 - 1 - d] {
                if y >= t.clip.1 && y < t.clip.3 && t.clip.0 < t.clip.2 {
                    let row = y as usize * t.w;
                    for p in &mut t.px[row + t.clip.0 as usize..row + t.clip.2 as usize] {
                        *p = blend(*p, c.bg, a);
                    }
                }
            }
        }
        t.clip = full;
    }

    pub fn has_cover(&self) -> bool {
        self.found.cover.is_some()
    }

    /// Solo la carátula, lo más grande que quepa. Si no hay, una nota.
    pub fn cover(&self, max: (u32, u32), text: &mut Text, skin: &Skin) -> Sheet {
        let c = &skin.panel;
        let Some(i) = &self.found.cover else {
            let side = max.0.min(max.1).max(1) as usize;
            let mut s = Sheet::new(side, side);
            s.px.fill(c.art_bg);
            let size = side as f32 * 0.6;
            let w = text.width("♪", size);
            let mut t = Target { px: &mut s.px, w: side, clip: (0, 0, side as i32, side as i32) };
            text.draw(&mut t, "♪", (side as f32 - w) / 2.0, (side as f32 * 0.68) as i32, size, blend(c.art_bg, c.normal, 160));
            return s;
        };
        let f = (max.0 as f32 / i.width() as f32).min(max.1 as f32 / i.height() as f32);
        let px = |n: u32, max: u32| ((n as f32 * f).round() as u32).clamp(1, max.max(1));
        let a = image::imageops::resize(i, px(i.width(), max.0), px(i.height(), max.1), FilterType::Triangle);
        let mut s = Sheet::new(a.width() as usize, a.height() as usize);
        for (d, p) in s.px.iter_mut().zip(a.pixels()) {
            *d = blend(c.art_bg, u32::from_be_bytes([0, p[0], p[1], p[2]]), p[3] as u32);
        }
        s
    }

    fn draw_cover(&mut self, t: &mut Target, text: &mut Text, skin: &Skin, y0: i32) {
        let (k, c) = (self.fit.0, skin.panel);
        let (x, y, side) = (ART.0 * k, (y0 + ART.1) * k, ART.2 * k);
        if let (Some(i), true) = (&self.found.cover, self.art.as_ref().is_none_or(|a| a.0 != side)) {
            let f = side as f32 / i.width().max(i.height()) as f32;
            let px = |n: u32| ((n as f32 * f).round() as u32).max(1);
            self.art = Some((side, image::imageops::resize(i, px(i.width()), px(i.height()), FilterType::Triangle)));
        }
        let mut put = |x: i32, y: i32, color: u32, a: u32| {
            if x >= t.clip.0 && x < t.clip.2 && y >= t.clip.1 && y < t.clip.3 {
                let d = &mut t.px[y as usize * t.w + x as usize];
                *d = blend(*d, color, a);
            }
        };
        if let Some((_, a)) = &self.art {
            let (dx, dy) = (x + (side - a.width() as i32) / 2, y + (side - a.height() as i32) / 2);
            for (px, py, p) in a.enumerate_pixels() {
                put(dx + px as i32, dy + py as i32, u32::from_be_bytes([0, p[0], p[1], p[2]]), p[3] as u32);
            }
        } else {
            for yy in 0..side {
                for xx in 0..side {
                    put(x + xx, y + yy, c.art_bg, 255);
                }
            }
        }
        let b = (k / 2).max(1);
        for d in 0..side {
            for e in 0..b {
                for (xx, yy) in [(d, e), (d, side - 1 - e), (e, d), (side - 1 - e, d)] {
                    put(x + xx, y + yy, c.normal, 64);
                }
            }
        }
        if self.art.is_none() {
            let size = 44.0 * k as f32;
            let w = text.width("♪", size);
            text.draw(t, "♪", x as f32 + (side as f32 - w) / 2.0, y + side / 2 + 13 * k, size, blend(c.art_bg, c.normal, 96));
        }
    }

    /// Sin letra: los datos de la canción.
    fn draw_info(&self, t: &mut Target, text: &mut Text, skin: &Skin, x: f32, top: i32) {
        let (k, c) = (self.fit.0 as f32, skin.panel);
        let w = (self.fit.1 - 4) as f32 * k;
        let mut y = top as f32 + 11.0 * k;
        text.bold = true;
        for s in text.wrap(&self.title, 10.4 * k, w).iter().take(3) {
            text.draw(t, s, x, y as i32, 10.4 * k, c.current);
            y += 10.5 * k;
        }
        text.bold = false;
        for (s, a) in [(&self.artist, 255), (&self.found.album, 176)] {
            if !s.is_empty() {
                let s = text.fit(s, SIZE * k, w);
                text.draw(t, &s, x, (y + k) as i32, SIZE * k, blend(c.bg, c.normal, a));
                y += 9.5 * k;
            }
        }
        if self.song.is_some() && !self.loading {
            text.draw(t, tr("Sin letra", "No lyrics"), x, (y + 8.0 * k) as i32, SIZE * k, blend(c.bg, c.normal, 144));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cover_alone_keeps_its_shape() {
        let (mut text, skin) = (Text::default(), Skin::bundled(0));
        let mut p = Panel::default();
        let s = p.cover((200, 120), &mut text, &skin);
        assert_eq!((s.w, s.h), (120, 120));
        assert!(s.px.iter().any(|&c| c != skin.panel.art_bg), "falta la nota");
        for (size, want) in [((500, 500), (120, 120)), ((40, 20), (200, 100)), ((10, 900), (1, 120))] {
            let red = RgbaImage::from_pixel(size.0, size.1, image::Rgba([255, 0, 0, 255]));
            p.set_found(Found { cover: Some(red), ..Found::default() });
            let s = p.cover((200, 120), &mut text, &skin);
            assert_eq!((s.w, s.h), want);
            assert!(s.px.iter().all(|&c| c == 0xFF0000));
        }
    }

    #[test]
    fn follows_the_song_and_seeks_by_line() {
        let mut text = Text::default();
        let mut p = Panel::default();
        p.set_song(Some(1));
        let lrc: String = (0..30).map(|i| format!("[00:{i:02}.00]línea {i}\n")).collect();
        p.set_found(Found { lyrics: crate::lyrics::parse(&lrc), ..Found::default() });
        assert_eq!(p.tick(&mut text, 2, 166, Some(10_000), 0.03), (true, false)); // aparece ya en su sitio
        assert_eq!(p.time_at((LYRICS_Y + LYRICS_H / 2) as f32), Some(10_000));
        assert_eq!(p.tick(&mut text, 2, 166, Some(10_100), 0.03), (false, false)); // quieta: no se redibuja
        assert_eq!(p.tick(&mut text, 2, 166, Some(11_000), 0.03), (true, true));
        while p.tick(&mut text, 2, 166, Some(11_000), 0.03).1 {}
        assert_eq!(p.time_at((LYRICS_Y + LYRICS_H / 2) as f32), Some(11_000));
        // Con la rueda se queda donde la dejan, sin salirse
        p.wheel(999.0);
        p.tick(&mut text, 2, 166, Some(11_000), 0.03);
        assert_eq!(p.time_at((LYRICS_Y + LYRICS_H / 2) as f32), Some(29_000));
        // Más arriba de la primera línea no hay nada que elegir
        p.wheel(-999.0);
        assert_eq!(p.time_at(LYRICS_Y as f32), None);
    }

    #[test]
    fn long_words_are_split() {
        let mut t = Text::default();
        let w = t.wrap("una palabralarguísimaquenocabe ya", 20.0, 80.0);
        assert!(w.len() > 3 && w.iter().all(|r| t.width(r, 20.0) <= 80.0), "{w:?}");
        assert_eq!(w.concat().replace(' ', ""), "unapalabralarguísimaquenocabeya");
        assert_eq!(t.wrap("", 20.0, 80.0), [""]);
    }
}
