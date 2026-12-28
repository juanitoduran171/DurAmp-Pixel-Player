//! Visualizador clásico de 76×16 px: espectro (19 barras con picos) u osciloscopio, con los
//! colores de viscolor.txt. Traducción de Vis.java.

use crate::skin::Sheet;
use std::time::Instant;

pub const W: usize = 76;
pub const H: usize = 16;
pub const N: usize = 512;
const BARS: usize = 19;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Off,
    Spectrum,
    Scope,
}

impl Mode {
    pub fn next(self) -> Mode {
        Mode::from_u8((self as u8 + 1) % 3)
    }
    pub fn from_u8(v: u8) -> Mode {
        match v {
            0 => Mode::Off,
            2 => Mode::Scope,
            _ => Mode::Spectrum,
        }
    }
}

pub const DEFAULT_COLORS: [u32; 24] = [
    0x000000, 0x182129, 0xEF3110, 0xCE2910, 0xD65A00, 0xD66600, 0xD67300, 0xC67B08, 0xDEA518, 0xD6B521, 0xBDDE29,
    0x94DE21, 0x29CE10, 0x32BE10, 0x39B510, 0x319C08, 0x299400, 0x188408, 0xFFFFFF, 0xD6D6DE, 0xB5BDBD, 0xA0AAAF,
    0x949CA5, 0x969696,
];

/// Últimas muestras que salieron hacia el altavoz (mezcladas a mono).
pub struct Tap {
    ring: Vec<f32>,
    at: usize,
    pub rate: u32,
    /// Cuadros que ya salieron de aquí pero aún no se oyen: esperan en el búfer de Windows
    pub delay: usize,
}

impl Tap {
    pub fn new() -> Self {
        Tap { ring: vec![0.0; 1 << 15], at: 0, rate: 44100, delay: 0 }
    }
    pub fn push(&mut self, s: f32) {
        let n = self.ring.len();
        self.ring[self.at % n] = s;
        self.at += 1;
    }
    pub fn read(&self, out: &mut [f32; N]) -> bool {
        let n = self.ring.len();
        let Some(from) = self.at.checked_sub(N + self.delay.min(n - N)) else { return false };
        for (i, o) in out.iter_mut().enumerate() {
            *o = self.ring[(from + i) % n];
        }
        true
    }
}

pub struct Vis {
    pub sheet: Sheet,
    bars: [f32; BARS],
    peaks: [f32; BARS],
    hold: [f32; BARS],
    last: Option<Instant>,
}

impl Vis {
    pub fn new() -> Self {
        Vis { sheet: Sheet::new(W, H), bars: [0.0; BARS], peaks: [0.0; BARS], hold: [0.0; BARS], last: None }
    }

    /// Calcula un cuadro. `samples` es None si no suena: las barras caen. Falso si no hay nada que mostrar.
    pub fn update(&mut self, mode: Mode, samples: Option<&[f32; N]>, rate: u32, colors: &[u32; 24]) -> bool {
        let now = Instant::now();
        let dt = self.last.map_or(0.03, |l| (now - l).as_secs_f32().min(0.2));
        self.last = Some(now);
        let pix = &mut self.sheet.px;
        for y in 0..H {
            for x in 0..W {
                pix[y * W + x] = colors[(x % 2 == 0 && y % 2 == 1) as usize];
            }
        }
        match mode {
            Mode::Off => false,
            Mode::Spectrum => {
                let target = samples.map_or([0.0; BARS], |s| spectrum(s, rate));
                let mut any = false;
                for i in 0..BARS {
                    // Sube al instante, cae ~45 px/s; el pico espera un poco y cae más lento
                    self.bars[i] = target[i].max(self.bars[i] - 45.0 * dt);
                    if self.bars[i] >= self.peaks[i] {
                        self.peaks[i] = self.bars[i];
                        self.hold[i] = 0.35;
                    } else {
                        self.hold[i] -= dt;
                        if self.hold[i] <= 0.0 {
                            self.peaks[i] = (self.peaks[i] - 14.0 * dt).max(0.0);
                        }
                    }
                    any |= self.bars[i] > 0.01 || self.peaks[i] > 0.5;
                    let x0 = i * 4;
                    for y in H - self.bars[i].round() as usize..H {
                        pix[y * W + x0..y * W + x0 + 3].fill(colors[2 + y]);
                    }
                    let py = H - self.peaks[i].round() as usize;
                    if self.peaks[i] >= 1.0 && py < H {
                        pix[py * W + x0..py * W + x0 + 3].fill(colors[23]);
                    }
                }
                any || samples.is_some()
            }
            Mode::Scope => {
                let Some(s) = samples else { return false };
                let mut prev = None;
                for x in 0..W {
                    let y = (7.5 - s[x * N / W] * 8.0 * 1.6).round().clamp(0.0, (H - 1) as f32) as usize;
                    let p = prev.unwrap_or(y);
                    for yy in p.min(y)..=p.max(y) {
                        let d = ((yy as f32 - 7.5).abs() / 2.0) as usize;
                        pix[yy * W + x] = colors[18 + d.min(4)];
                    }
                    prev = Some(y);
                }
                true
            }
        }
    }
}

fn spectrum(samples: &[f32; N], rate: u32) -> [f32; BARS] {
    use std::f32::consts::PI;
    let (mut re, mut im) = ([0f32; N], [0f32; N]);
    let bits = N.trailing_zeros();
    for i in 0..N {
        let w = 0.5 - 0.5 * (2.0 * PI * i as f32 / (N - 1) as f32).cos();
        re[i.reverse_bits() >> (usize::BITS - bits)] = samples[i] * w;
    }
    let mut size = 2;
    while size <= N {
        let half = size / 2;
        for j in 0..half {
            let (wi, wr) = (-2.0 * PI * j as f32 / size as f32).sin_cos();
            for a in (j..N).step_by(size) {
                let b = a + half;
                let (tr, ti) = (re[b] * wr - im[b] * wi, re[b] * wi + im[b] * wr);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        size *= 2;
    }
    let rate = rate as f64;
    let (lo, hi) = (50f64, (rate / 2.0).min(16000.0));
    let mut out = [0.0; BARS];
    for (i, o) in out.iter_mut().enumerate() {
        let f0 = lo * (hi / lo).powf(i as f64 / BARS as f64);
        let f1 = lo * (hi / lo).powf((i + 1) as f64 / BARS as f64);
        let k0 = ((f0 * N as f64 / rate) as usize).max(1);
        let k1 = ((f1 * N as f64 / rate).ceil() as usize).max(k0 + 1).min(N / 2);
        let mag = (k0..k1).map(|k| re[k].hypot(im[k])).fold(0.0, f32::max) as f64;
        // Los agudos tienen menos energía: se compensan
        let db = 20.0 * (mag / (N as f64 / 4.0) + 1e-9).log10() + 3.0 * ((f0 * f1).sqrt() / 1000.0).log2();
        *o = (((db + 54.0) / 54.0) as f32 * H as f32).clamp(0.0, H as f32);
    }
    out
}

/// Amplía el visualizador a píxeles nítidos, lo más grande que quepa. Más alto que ancho: en la ventana es muy chato.
pub fn enlarge(s: &Sheet, max: (u32, u32)) -> Sheet {
    let kx = (max.0 as usize / s.w).max(1);
    let ky = (max.1 as usize / s.h).clamp(1, kx * 2);
    let mut out = Sheet::new(s.w * kx, s.h * ky);
    let w = out.w;
    for (i, d) in out.px.iter_mut().enumerate() {
        *d = s.px[i / w / ky * s.w + i % w / kx];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enlarged_keeps_the_pixels_and_fits() {
        let mut s = Sheet::new(W, H);
        s.px.iter_mut().enumerate().for_each(|(i, p)| *p = i as u32);
        for max in [(200, 120), (250, 150), (400, 60)] {
            let b = enlarge(&s, max);
            assert!(b.w <= max.0 as usize && b.h <= max.1 as usize && b.w % W == 0 && b.h % H == 0, "{} x {}", b.w, b.h);
            assert_eq!((b.px[0], *b.px.last().unwrap()), (0, (W * H - 1) as u32));
            assert_eq!(b.px[b.w - 1], W as u32 - 1);
        }
    }

    #[test]
    fn a_tone_lights_its_own_bar() {
        let mut s = [0f32; N];
        for (i, v) in s.iter_mut().enumerate() {
            *v = (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 44100.0).sin();
        }
        let b = spectrum(&s, 44100);
        let top = (0..BARS).max_by(|&x, &y| b[x].total_cmp(&b[y])).unwrap();
        assert!((9..=11).contains(&top), "barra {top}: {b:?}");
        assert!(b[18] < 4.0);
    }
}
