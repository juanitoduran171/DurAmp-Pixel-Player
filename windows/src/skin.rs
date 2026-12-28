//! Skins clásicos (.wsz = zip con main.bmp, cbuttons.bmp, ...) y el lienzo de píxeles donde se dibujan.
//! Las hojas que le falten a un skin se toman del skin DurAmp incluido.

use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::Path;
use std::rc::Rc;

/// Imagen de píxeles 0x00RRGGBB; también es el lienzo de la ventana (a escala 1).
#[derive(Clone)]
pub struct Sheet {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
}

/// Rectángulo de recorte: x0, y0, x1, y1.
pub type Clip = (i32, i32, i32, i32);

impl Sheet {
    pub fn new(w: usize, h: usize) -> Self {
        Sheet { w, h, px: vec![0; w * h] }
    }

    pub fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        let (x0, x1) = (x.clamp(0, self.w as i32) as usize, (x + w).clamp(0, self.w as i32) as usize);
        for yy in y.max(0)..(y + h).min(self.h as i32) {
            let row = yy as usize * self.w;
            self.px[row + x0..row + x1.max(x0)].fill(c);
        }
    }

    /// Copia un recorte de `src`. Falso (sin dibujar) si el recorte no cabe en la hoja.
    #[allow(clippy::too_many_arguments)]
    pub fn blit(&mut self, src: &Sheet, sx: i32, sy: i32, w: i32, h: i32, dx: i32, dy: i32, clip: Option<Clip>) -> bool {
        if sx < 0 || sy < 0 || sx + w > src.w as i32 || sy + h > src.h as i32 {
            return false;
        }
        let c = clip.unwrap_or((0, 0, self.w as i32, self.h as i32));
        let (x0, x1) = (dx.max(c.0).max(0), (dx + w).min(c.2).min(self.w as i32));
        let (y0, y1) = (dy.max(c.1).max(0), (dy + h).min(c.3).min(self.h as i32));
        if x0 >= x1 {
            return true;
        }
        for y in y0..y1 {
            let s = (sy + y - dy) as usize * src.w + (sx + x0 - dx) as usize;
            let d = y as usize * self.w + x0 as usize;
            let n = (x1 - x0) as usize;
            self.px[d..d + n].copy_from_slice(&src.px[s..s + n]);
        }
        true
    }
}

pub struct Skin {
    sheets: HashMap<String, Sheet>,
    base: Option<Rc<Skin>>,
    pub normal: u32,
    pub current: u32,
    pub normal_bg: u32,
    pub selected_bg: u32,
    pub vis_colors: [u32; 24],
    /// Marco de gen.bmp, si el skin lo trae
    pub gen: Option<Gen>,
    /// Colores del panel de carátula y letra
    pub panel: Colors,
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Colors {
    pub bg: u32,
    pub normal: u32,
    pub current: u32,
    pub art_bg: u32,
}

/// Dónde está cada letra (x, ancho) del alfabeto de gen.bmp.
pub struct Gen {
    pub letters: [(i32, i32); 26],
}

/// Fila del alfabeto de gen.bmp con la ventana activa; 8 más abajo, inactiva
pub const GEN_LETTERS: i32 = 88;

pub const BUNDLED: [(&str, &[u8]); 2] = [
    ("DurAmp", include_bytes!("../../app/src/main/assets/skins/DurAmp.wsz")),
    ("DurAmp AMOLED", include_bytes!("../../app/src/main/assets/skins/DurAmp AMOLED.wsz")),
];

const MAX_ENTRY: u64 = 8_000_000;

impl Skin {
    pub fn bundled(i: usize) -> Rc<Skin> {
        Rc::new(Skin::parse(BUNDLED[i].1, None).expect("skin incluido"))
    }

    pub fn load(path: &Path, base: &Rc<Skin>) -> Result<Skin, String> {
        let data = std::fs::read(path).map_err(|e| e.to_string())?;
        Skin::parse(&data, Some(base.clone()))
    }

    pub fn parse(data: &[u8], base: Option<Rc<Skin>>) -> Result<Skin, String> {
        let mut zip = zip::ZipArchive::new(Cursor::new(data)).map_err(|e| e.to_string())?;
        // Colores clásicos si el skin no trae pledit.txt / viscolor.txt
        let mut s = Skin {
            sheets: HashMap::new(),
            base,
            normal: 0x00FF00,
            current: 0xFFFFFF,
            normal_bg: 0,
            selected_bg: 0x0000C6,
            vis_colors: crate::vis::DEFAULT_COLORS,
            gen: None,
            panel: Colors::default(),
        };
        for i in 0..zip.len() {
            let Ok(f) = zip.by_index(i) else { continue };
            if f.is_dir() {
                continue;
            }
            let name = f.name().replace('\\', "/").to_lowercase();
            let name = name.rsplit('/').next().unwrap_or("").to_string();
            let bmp = name.strip_suffix(".bmp");
            if bmp.is_none() && name != "viscolor.txt" && name != "pledit.txt" {
                continue;
            }
            // El límite se aplica al leer: el tamaño que declara el zip puede ser falso
            let mut buf = Vec::new();
            if f.take(MAX_ENTRY + 1).read_to_end(&mut buf).is_err() || buf.len() as u64 > MAX_ENTRY {
                continue;
            }
            if let Some(key) = bmp {
                if !s.sheets.contains_key(key) {
                    if let Some(img) = decode_bmp(&buf) {
                        s.sheets.insert(key.to_string(), img);
                    }
                }
                continue;
            }
            let txt: String = buf.iter().map(|&b| b as char).collect();
            if name == "viscolor.txt" {
                parse_vis_colors(&txt, &mut s.vis_colors);
            } else {
                s.parse_pledit(&txt);
            }
        }
        if !s.sheets.contains_key("main") {
            return Err(crate::tr("El archivo no tiene main.bmp", "The file has no main.bmp").into());
        }
        s.gen = s.own("gen").and_then(find_gen);
        s.panel = Colors { bg: s.normal_bg, normal: s.normal, current: s.current, art_bg: s.selected_bg };
        if let (Some(_), Some(g)) = (&s.gen, s.own("genex").filter(|g| g.w >= 86)) {
            // Fondo y texto de los elementos, fondo de la ventana y texto resaltado
            let (bg, normal, art_bg, hi) = (g.px[48], g.px[50], g.px[52], g.px[84]);
            s.panel = Colors { bg, normal, art_bg, current: if hi != bg && hi != normal { hi } else { g.px[56] } };
        }
        Ok(s)
    }

    fn parse_pledit(&mut self, txt: &str) {
        for line in txt.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim().trim_start_matches('#');
            let Some(c) = v.get(..6).and_then(|h| u32::from_str_radix(h, 16).ok()) else { continue };
            match k.trim().to_lowercase().as_str() {
                "normal" => self.normal = c,
                "current" => self.current = c,
                "normalbg" => self.normal_bg = c,
                "selectedbg" => self.selected_bg = c,
                _ => {}
            }
        }
    }

    /// La hoja del propio skin, sin recurrir al incluido.
    pub fn own(&self, name: &str) -> Option<&Sheet> {
        self.sheets.get(name)
    }

    pub fn sheet(&self, name: &str) -> Option<&Sheet> {
        self.sheets.get(name).or_else(|| self.base.as_ref()?.sheets.get(name))
    }

    /// Como `sheet`, pero solo acepta la hoja propia si tiene el tamaño mínimo.
    pub fn sheet_min(&self, name: &str, w: usize, h: usize) -> Option<&Sheet> {
        let ok = |s: &&Sheet| s.w >= w && s.h >= h;
        self.sheets.get(name).filter(ok).or_else(|| self.base.as_ref()?.sheets.get(name).filter(ok))
    }
}

/// Algunos skins solo traen el alfabeto y el resto en un color: esos no sirven de marco.
fn find_gen(g: &Sheet) -> Option<Gen> {
    let y0 = GEN_LETTERS as usize;
    if g.w < 180 || g.h < y0 + 7 {
        return None;
    }
    let at = |x: usize, y: usize| g.px[y * g.w + x];
    let mut colors = std::collections::HashSet::new();
    colors.extend((0..20).step_by(2).flat_map(|y| (0..155).step_by(3).map(move |x| at(x, y))));
    colors.extend((42..71).step_by(2).flat_map(|y| (0..178).step_by(3).map(move |x| at(x, y))));
    if colors.len() < 6 {
        return None;
    }
    let sep = at(0, y0);
    let (mut letters, mut x) = ([(0, 0); 26], 1);
    for l in &mut letters {
        let end = (x..g.w).find(|&e| at(e, y0) == sep).unwrap_or(g.w);
        if end <= x {
            return None;
        }
        // Sin las columnas vacías de los lados: el color de fondo es el que más se repite
        let cell = |x: usize| (y0..y0 + 7).map(move |y| at(x, y));
        let mut count: HashMap<u32, u32> = HashMap::new();
        (x..end).flat_map(cell).for_each(|c| *count.entry(c).or_default() += 1);
        let bg = count.into_iter().max_by_key(|c| (c.1, c.0))?.0;
        let ink = |&x: &usize| cell(x).any(|c| c != bg);
        let a = (x..end).find(ink).unwrap_or(x);
        let b = (x..end).rev().find(ink).unwrap_or(end - 1);
        *l = (a as i32, (b + 1 - a) as i32);
        x = end + 1;
    }
    Some(Gen { letters })
}

fn decode_bmp(data: &[u8]) -> Option<Sheet> {
    let mut r = image::ImageReader::with_format(Cursor::new(data), image::ImageFormat::Bmp);
    let mut lim = image::Limits::default();
    lim.max_image_width = Some(4096);
    lim.max_image_height = Some(4096);
    r.limits(lim);
    let img = r.decode().ok()?.to_rgb8();
    let px = img.pixels().map(|p| u32::from_be_bytes([0, p[0], p[1], p[2]])).collect();
    Some(Sheet { w: img.width() as usize, h: img.height() as usize, px })
}

fn parse_vis_colors(txt: &str, out: &mut [u32; 24]) {
    let rows = txt.lines().filter_map(|l| {
        let l = l.split("//").next()?;
        let mut n = l.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).map(|s| s.parse::<u32>().unwrap_or(255).min(255));
        Some(n.next()? << 16 | n.next()? << 8 | n.next()?)
    });
    for (o, c) in out.iter_mut().zip(rows) {
        *o = c;
    }
}

/// Posición (columna, fila) de un carácter en text.bmp.
fn glyph(ch: char) -> Option<(i32, i32)> {
    const ROWS: [&str; 3] = ["abcdefghijklmnopqrstuvwxyz\"@", "0123456789….:()-'!_+\\/[]^&%,=$#", "åöä?*"];
    let find = |c: char| ROWS.iter().enumerate().find_map(|(r, s)| s.chars().position(|g| g == c).map(|i| (i as i32, r as i32)));
    let l = ch.to_lowercase().next().unwrap_or(ch);
    let l = match l {
        '<' => '(',
        '>' => ')',
        '{' => '[',
        '}' => ']',
        ';' => ':',
        '|' => '/',
        '~' => '-',
        '`' => '\'',
        c => c,
    };
    find(l).or_else(|| find(unicode_normalization::UnicodeNormalization::nfd(std::iter::once(l)).next()?))
}

/// Texto de 5×6 px con la fuente del skin.
pub fn draw_text(c: &mut Sheet, skin: &Skin, s: &str, x: i32, y: i32, clip: Option<Clip>) {
    let Some(t) = skin.sheet_min("text", 155, 18) else { return };
    for (i, ch) in s.chars().enumerate() {
        let gx = x + i as i32 * 5;
        if gx > c.w as i32 || gx < -5 {
            continue;
        }
        let (gc, gr) = glyph(ch).unwrap_or((30, 0));
        c.blit(t, gc * 5, gr * 6, 5, 6, gx, y, clip);
    }
}

/// Como `draw_text`, pero solo la tinta, en `color`: para ponerlo sobre cualquier fondo.
pub fn draw_ink(c: &mut Sheet, skin: &Skin, s: &str, x: i32, y: i32, color: u32) {
    let Some(t) = skin.sheet_min("text", 155, 18) else { return };
    let bg = t.px[30 * 5]; // el espacio
    for (i, ch) in s.chars().enumerate() {
        let (gc, gr) = glyph(ch).unwrap_or((30, 0));
        for (dy, dx) in (0..6).flat_map(|dy| (0..5).map(move |dx| (dy, dx))) {
            if t.px[(gr * 6 + dy) as usize * t.w + (gc * 5 + dx) as usize] != bg {
                c.fill(x + i as i32 * 5 + dx, y + dy, 1, 1, color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_skins_have_every_sheet() {
        for i in 0..BUNDLED.len() {
            let s = Skin::bundled(i);
            for n in ["main", "titlebar", "cbuttons", "numbers", "playpaus", "monoster", "shufrep", "posbar", "volume", "balance", "text", "eqmain", "pledit"] {
                assert!(s.own(n).is_some(), "falta {n}");
            }
            assert!(s.gen.is_some() && s.panel.current == 0xE5EA31 && s.panel.normal == 0xC9CCC4);
            assert_eq!(s.current, 0xE5EA31);
            assert_eq!(s.vis_colors[2], 0xE5EA31);
        }
    }

    #[test]
    fn glyphs_ignore_accents() {
        assert_eq!(glyph('É'), glyph('e'));
        assert_eq!(glyph('ñ'), glyph('n'));
        assert_eq!(glyph('Å'), Some((0, 2)));
        assert_eq!(glyph('日'), None);
    }

    #[test]
    fn garbage_is_an_error() {
        assert!(Skin::parse(b"no es un zip", None).is_err());
    }
}
