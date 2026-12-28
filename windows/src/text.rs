//! Texto suavizado de la lista, con las fuentes de Windows, a la resolución real de la ventana.

use ab_glyph::{point, Font, FontVec, GlyphId, PxScale, ScaleFont};
use std::collections::HashMap;

struct Glyph {
    x: i32,
    y: i32,
    w: usize,
    a: Vec<u8>,
}

/// En orden de preferencia; las de respaldo (símbolos, chino, japonés, coreano) se cargan solo si hacen falta.
const FILES: [&str; 7] = ["segoeui.ttf", "arial.ttf", "seguisym.ttf", "msyh.ttc", "YuGothM.ttc", "malgun.ttf", BOLD];
const BOLD: &str = "segoeuib.ttf";

#[derive(Default)]
pub struct Text {
    fonts: Vec<Option<FontVec>>,
    tried: [bool; FILES.len()],
    /// Usa la negrita, donde la haya
    pub bold: bool,
    chars: HashMap<(char, bool), (usize, GlyphId)>,
    glyphs: HashMap<(usize, GlyphId, u32), Glyph>,
}

/// Lienzo de la ventana real.
pub struct Target<'a> {
    pub px: &'a mut [u32],
    pub w: usize,
    /// x0, y0, x1, y1 (dentro del lienzo)
    pub clip: (i32, i32, i32, i32),
}

impl Text {
    fn lookup(&mut self, ch: char) -> Option<(usize, GlyphId)> {
        if let Some(&g) = self.chars.get(&(ch, self.bold)) {
            return Some(g);
        }
        let mut found = None;
        if self.fonts.is_empty() {
            self.fonts.resize_with(FILES.len(), || None);
            self.tried = [false; FILES.len()];
        }
        let last = FILES.len() - 1;
        for i in self.bold.then_some(last).into_iter().chain(0..last) {
            if !std::mem::replace(&mut self.tried[i], true) {
                let dir = std::env::var("WINDIR").unwrap_or("C:\\Windows".into());
                let data = std::fs::read(format!("{dir}\\Fonts\\{}", FILES[i])).ok();
                self.fonts[i] = data.and_then(|d| FontVec::try_from_vec_and_index(d, 0).ok());
            }
            let Some(f) = &self.fonts[i] else { continue };
            let id = f.glyph_id(ch);
            if id.0 != 0 {
                found = Some((i, id));
                break;
            }
            // Si no está en ninguna, el recuadro de la primera disponible
            found = found.or(Some((i, id)));
        }
        if let Some(g) = found {
            self.chars.insert((ch, self.bold), g);
        }
        found
    }

    fn advance(&mut self, ch: char, size: f32) -> f32 {
        let Some((f, id)) = self.lookup(ch) else { return 0.0 };
        self.fonts[f].as_ref().unwrap().as_scaled(PxScale::from(size)).h_advance(id)
    }

    pub fn width(&mut self, s: &str, size: f32) -> f32 {
        s.chars().map(|c| self.advance(c, size)).sum()
    }

    /// Recorta con "…" si no cabe en `max`.
    pub fn fit(&mut self, s: &str, size: f32, max: f32) -> String {
        if self.width(s, size) <= max {
            return s.into();
        }
        let (mut out, mut w) = (String::new(), self.advance('…', size));
        for c in s.chars() {
            w += self.advance(c, size);
            if w > max {
                break;
            }
            out.push(c);
        }
        out.push('…');
        out
    }

    /// Corta en filas de ancho `max`, por palabras; una palabra que no cabe sola se parte.
    pub fn wrap(&mut self, s: &str, size: f32, max: f32) -> Vec<String> {
        let (mut out, mut row) = (Vec::new(), String::new());
        for word in s.split_whitespace() {
            if !row.is_empty() {
                if self.width(&row, size) + self.width(" ", size) + self.width(word, size) <= max {
                    row.push(' ');
                } else {
                    out.push(std::mem::take(&mut row));
                }
            }
            let mut w = self.width(&row, size);
            for c in word.chars() {
                let a = self.advance(c, size);
                if w + a > max && !row.is_empty() {
                    out.push(std::mem::take(&mut row));
                    w = 0.0;
                }
                row.push(c);
                w += a;
            }
        }
        if !row.is_empty() || out.is_empty() {
            out.push(row);
        }
        out
    }

    /// Dibuja con la línea base en `base`.
    pub fn draw(&mut self, t: &mut Target, s: &str, x: f32, base: i32, size: f32, color: u32) {
        let mut x = x;
        for ch in s.chars() {
            let Some((f, id)) = self.lookup(ch) else { continue };
            let font = self.fonts[f].as_ref().unwrap();
            let g = self.glyphs.entry((f, id, size.to_bits())).or_insert_with(|| {
                let Some(o) = font.outline_glyph(id.with_scale_and_position(size, point(0.0, 0.0))) else {
                    return Glyph { x: 0, y: 0, w: 1, a: vec![] };
                };
                let b = o.px_bounds();
                let w = b.width().ceil().max(1.0) as usize;
                let mut a = vec![0; w * b.height().ceil() as usize];
                o.draw(|gx, gy, c| {
                    if let Some(p) = a.get_mut(gy as usize * w + gx as usize) {
                        *p = (c * 255.0) as u8;
                    }
                });
                Glyph { x: b.min.x as i32, y: b.min.y as i32, w, a }
            });
            let gx = x.round() as i32 + g.x;
            for (r, row) in g.a.chunks(g.w).enumerate() {
                let y = base + g.y + r as i32;
                if y < t.clip.1 || y >= t.clip.3 {
                    continue;
                }
                for (c, &a) in row.iter().enumerate() {
                    let px = gx + c as i32;
                    if a > 0 && px >= t.clip.0 && px < t.clip.2 {
                        let d = &mut t.px[y as usize * t.w + px as usize];
                        *d = blend(*d, color, a as u32);
                    }
                }
            }
            x += font.as_scaled(PxScale::from(size)).h_advance(id);
        }
    }
}

/// Mezcla `b` sobre `a` con opacidad 0..255.
pub fn blend(a: u32, b: u32, alpha: u32) -> u32 {
    let ch = |s: u32| {
        let (x, y) = (a >> s & 0xFF, b >> s & 0xFF);
        ((x * (255 - alpha) + y * alpha + 127) / 255) << s
    };
    ch(16) | ch(8) | ch(0)
}
