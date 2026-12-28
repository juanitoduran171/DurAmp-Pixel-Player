//! Motor de "Spectrum Analyzer" de Seven Phases (v1.09), portado a Rust desde la versión de Android:
//! https://github.com/seven-phases/spectrum-analyzer
//!
//! Se respeta el orden de las operaciones y la precisión del original (f32 en los filtros y acumuladores,
//! f64 en la conversión a dB).
//
// The MIT License (MIT)
// Copyright (c) 2008-2015 Max Mikhailov
//
// Permission is hereby granted, free of charge, to any person obtaining a copy of this software and
// associated documentation files (the "Software"), to deal in the Software without restriction,
// including without limitation the rights to use, copy, modify, merge, publish, distribute,
// sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all copies or
// substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT
// NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
// NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES
// OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN
// CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

use std::f64::consts::{LN_10, LN_2, PI};

// ------------------------------------------------------------ ajustes (sa.settings.h)

pub const INPUT_CHANNEL: usize = 0;
pub const PEAK_ENABLE: usize = 1;
pub const PEAK_DECAY: usize = 2;
pub const AVRG_ENABLE: usize = 3;
pub const AVRG_TIME: usize = 4;
pub const AVRG_BAR_TYPE: usize = 5;
pub const AVRG_BAR_SIZE: usize = 6;
pub const HOLD_ENABLE: usize = 7;
pub const HOLD_INFINITE: usize = 8;
pub const HOLD_TIME: usize = 9;
pub const HOLD_DECAY: usize = 10;
pub const HOLD_BAR_TYPE: usize = 11;
pub const HOLD_BAR_SIZE: usize = 12;
pub const LEVEL_CEIL: usize = 13;
pub const LEVEL_RANGE: usize = 14;
pub const LEVEL_GRID: usize = 15;
pub const FREQ_GRID_TYPE: usize = 16;
pub const BANDS_PER_OCTAVE: usize = 17;
pub const AVRG_SLOPE: usize = 18;
pub const PEAK_COLOR: usize = 19;
pub const HOLD_COLOR: usize = 20;
pub const AVRG_COLOR: usize = 21;
pub const GRID_BORDER_COLOR: usize = 22;
pub const GRID_LINE_COLOR: usize = 23;
pub const GRID_LABEL_COLOR: usize = 24;
pub const BKG_TOP_COLOR: usize = 25;
pub const BKG_BOTTOM_COLOR: usize = 26;
pub const COUNT: usize = 27;
/// Los presets no llevan colores
pub const IN_PRESET: usize = PEAK_COLOR;

/// Mínimo, máximo y valor por defecto (los colores no tienen límites).
const DESC: [(i32, i32, i32); IN_PRESET] = [
    (0, 3, 2), // izquierdo, derecho, ambos, mezcla
    (0, 1, 1),
    (1, 60, 15), // dB/s
    (0, 1, 1),
    (100, 20000, 3000), // ms
    (0, 2, 1),          // barras, curva, curva rellena
    (1, 4, 3),
    (0, 1, 1),
    (0, 1, 0),
    (0, 20000, 2000),
    (1, 60, 3),
    (0, 2, 1),
    (1, 4, 2),
    (-80, 20, 3), // dB
    (10, 120, 51),
    (2, 12, 5),
    (0, 1, 0),  // décadas, octavas
    (0, 2, 2),  // 3, 4 o 6 bandas por octava
    (-6, 12, 0), // × 0,5 dB por octava
];
pub const COLORS: [u32; COUNT - IN_PRESET] =
    [0xCC2080F0, 0x99FFFFFF, 0xEBC0C0C0, 0x5EFFFFFF, 0x21FFFFFF, 0x8FFFFFFF, 0xFF505050, 0xFF101010];

pub type Preset = [i32; IN_PRESET];
pub const PRESETS: [(&str, Preset); 9] = [
    ("Ancient", [0, 1, 12, 0, 6000, 0, 4, 1, 0, 3000, 3, 0, 4, 0, 42, 10, 1, 0, 0]),
    ("Medieval", [0, 1, 18, 1, 2000, 0, 4, 1, 0, 6000, 2, 0, 3, -3, 48, 6, 1, 1, 0]),
    ("Modern 1", [2, 1, 15, 1, 3000, 1, 3, 1, 0, 2000, 3, 1, 2, -2, 52, 5, 0, 2, 0]),
    ("Modern 2", [2, 1, 20, 1, 500, 1, 3, 1, 0, 0, 2, 1, 2, -2, 52, 5, 0, 2, 0]),
    (".2 Short RMS, Slow Peak", [2, 0, 18, 1, 500, 1, 2, 1, 0, 0, 2, 1, 2, -3, 48, 6, 1, 2, 0]),
    (".2 Long RMS, Fast Peak", [2, 0, 15, 1, 6000, 1, 2, 1, 0, 0, 15, 1, 2, -3, 48, 6, 1, 2, 0]),
    ("Broken Pixels", [3, 0, 12, 1, 500, 0, 4, 1, 0, 4000, 48, 0, 4, -3, 54, 12, 1, 2, 0]),
    ("Modern Fill Me", [2, 0, 24, 1, 4000, 2, 2, 1, 0, 0, 12, 2, 2, -2, 52, 5, 0, 2, 3]),
    ("Logic", LOGIC),
];
/// El de entrada, como en Android
pub const LOGIC: Preset = [2, 1, 15, 0, 3000, 1, 3, 0, 0, 2000, 3, 1, 2, 5, 51, 5, 1, 0, 0];

pub fn default_preset() -> Preset {
    DESC.map(|d| d.2)
}

pub fn clamp(i: usize, v: i32) -> i32 {
    DESC.get(i).map_or(v, |d| v.clamp(d.0, d.1))
}

// ------------------------------------------------------------ constantes (sp/base.h, config)

const ADN: f32 = 1e-10; // contra los números denormales, -200 dB
pub const POLL_MS: u32 = 48;
const INF_EDGE: f64 = -200.0; // dB
pub const MAX_BANDS: usize = 64;
const FRAME: usize = 256;
const BPO: [i32; 3] = [3, 4, 6];

fn g2db(v: f64) -> f64 {
    (20.0 / LN_10) * v.ln()
}

type Bank = [f32; MAX_BANDS];

/// Banco de filtros (src/analyzer.h).
pub struct Filters {
    k0: Bank,
    k1: Bank,
    k2: Bank,
    em: Bank,
    /// Estados por canal
    z0: [Bank; 2],
    z1: [Bank; 2],
    zlp: [f32; 2],
    /// Picos y sumas desde la última lectura
    peak: Bank,
    sum: Bank,
    counter: usize,
    clear: bool,
    pub freq_min: f64,
    pub freq_max: f64,
    pub bands: usize,
    /// Con relleno a múltiplos de 4; el 0 es el de abajo, sin banda
    n: usize,
}

impl Filters {
    /// `per_octave`: índice de `BANDS_PER_OCTAVE`.
    pub fn new(fs: u32, per_octave: usize) -> Filters {
        let z = [0.0; MAX_BANDS];
        let mut a = Filters {
            k0: z, k1: z, k2: z, em: z, z0: [z; 2], z1: [z; 2], zlp: [0.0; 2], peak: z, sum: z,
            counter: 1, clear: true, freq_min: 0.0, freq_max: 0.0, bands: 0, n: 0,
        };
        let (fs, bpo) = (fs as f64, BPO[per_octave]);
        let (fmin, fmax) = (22.0, 29000.0);
        let k = (LN_2 * (1.0 / bpo as f64)).exp();
        let mut f = 15.625;
        while f < fmin {
            f *= k;
        }
        a.freq_min = f;
        let fanc = 1000.0;
        let fedg = 0.94 * 0.5 * fs;
        let i = (0.5 + (fedg / (fanc * k.sqrt())).ln() / k.ln()) as i32;
        let fli = 1.0 / (fanc * k.powf(i as f64));
        let r = (1.0 - (fedg / k.sqrt()) * fli) * fli * fli;
        let ferr = [0.904, 0.905, 0.909][per_octave];
        let mut ff = (f / k.sqrt()) * (1.0 - r * f * f);
        loop {
            let n = a.bands;
            a.set_coeffs(n, fs, ff, 2.0 * bpo as f64, ferr);
            let e = emphasis(bpo, ff, fedg);
            a.em[n] = (e * e) as f32; // se usan pico y promedio al cuadrado
            ff = f * k.sqrt() * (1.0 - r * f * f);
            if ff > fedg + 1.0 || ff > fmax || n + 2 > MAX_BANDS {
                break;
            }
            a.bands += 1;
            a.freq_max = f;
            f *= k;
        }
        a.n = (1 + a.bands).div_ceil(4) * 4;
        a
    }

    /// Los coeficientes se guardan en f32 y k0 se calcula con los ya redondeados (sp::twoPoleLPCoeffs).
    fn set_coeffs(&mut self, n: usize, fs: f64, f: f64, q: f64, prewrap: f64) {
        let w = 2.0 * PI * f / fs;
        let y = w.sin() / (q * (1.0 + (w * prewrap).cos()));
        let a = 1.0 / (1.0 + y);
        self.k2[n] = (a * (y - 1.0)) as f32;
        self.k1[n] = (a * 2.0 * w.cos()) as f32;
        self.k0[n] = ((0.5 / q) * (1.0 - self.k1[n] as f64 - self.k2[n] as f64)) as f32;
    }

    pub fn process(&mut self, frames: &[[f32; 2]], channel: i32) {
        for c in frames.chunks(FRAME) {
            let (mut p, mut a) = ([0.0; MAX_BANDS], [0.0; MAX_BANDS]);
            for f in c {
                match channel {
                    0 => self.tick(0, f[0], &mut p, &mut a),
                    1 => self.tick(0, f[1], &mut p, &mut a),
                    3 => self.tick(0, (f[0] + f[1]) * 0.5, &mut p, &mut a),
                    _ => {
                        self.tick(0, f[0], &mut p, &mut a);
                        self.tick(1, f[1], &mut p, &mut a);
                    }
                }
            }
            let n = c.len() * if channel == 2 { 2 } else { 1 };
            if std::mem::take(&mut self.clear) {
                self.counter = 0;
                self.peak = [0.0; MAX_BANDS];
                self.sum = [0.0; MAX_BANDS];
            }
            self.counter += n;
            for i in 0..self.n {
                self.peak[i] = self.peak[i].max(p[i] * self.em[i]);
                self.sum[i] += a[i] * self.em[i];
            }
        }
    }

    #[inline]
    fn tick(&mut self, ch: usize, x: f32, peak: &mut Bank, sum: &mut Bank) {
        let x0 = x + ADN;
        let input = x0 + self.zlp[ch];
        self.zlp[ch] = x0;
        let (z0, z1) = (&mut self.z0[ch], &mut self.z1[ch]);
        // Cada banda es su pasabajos menos el anterior (con la salida retrasada una muestra)
        let mut below = [0.0; MAX_BANDS];
        below[1..].copy_from_slice(&z0[..MAX_BANDS - 1]);
        for m in 0..self.n.min(MAX_BANDS) {
            let x = z0[m];
            z0[m] = input * self.k0[m] + x * self.k1[m] + z1[m] * self.k2[m];
            z1[m] = x;
            let y = x - below[m];
            let yy = y * y;
            peak[m] = if yy > peak[m] { yy } else { peak[m] };
            sum[m] += yy;
        }
    }
}

fn emphasis(bpo: i32, f: f64, fedg: f64) -> f64 {
    let base = 1.025; // +0,21 dB
    let f = f * (1.0 / fedg);
    if bpo == 6 {
        return base + 2.2 * f * f * f - 1.25 * f * f * f * f * f;
    }
    base + f * f
}

/// sp::Meter, en dB y ms.
#[derive(Clone, Copy)]
struct Meter {
    peak: f64,
    hold: f64,
    hold_time: i32,
}

impl Meter {
    const REST: Meter = Meter { peak: INF_EDGE, hold: INF_EDGE, hold_time: 0 };

    fn tick(&mut self, value: f64, s: &[i32; COUNT]) {
        let poll = 0.001 * POLL_MS as f64;
        self.peak = (self.peak - s[PEAK_DECAY] as f64 * poll).max(value);
        if self.hold_time > 0 {
            self.hold_time -= POLL_MS as i32;
        } else if s[HOLD_INFINITE] == 0 {
            self.hold -= s[HOLD_DECAY] as f64 * poll;
        }
        if self.hold < value {
            self.hold = value;
            self.hold_time = s[HOLD_TIME];
        }
    }
}

/// sp::Averager: media móvil con retardo circular.
#[derive(Clone)]
struct Averager {
    data: Vec<f64>,
    head: usize,
    tail: usize,
    size: usize,
    value: f64,
}

impl Averager {
    const CAPACITY: usize = 20000 / POLL_MS as usize + 1;

    fn new() -> Averager {
        Averager { data: vec![0.0; Self::CAPACITY], head: 0, tail: 0, size: 0, value: 0.0 }
    }

    fn put(&mut self, v: f64) {
        self.head = self.head.checked_sub(1).unwrap_or(Self::CAPACITY - 1);
        self.data[self.head] = v;
    }

    fn take(&mut self) -> f64 {
        self.tail = self.tail.checked_sub(1).unwrap_or(Self::CAPACITY - 1);
        self.data[self.tail]
    }

    fn tick(&mut self, v: f64, inf: f64, size: usize) -> f64 {
        self.resize(size.min(Self::CAPACITY));
        self.value += v;
        self.put(v);
        self.value -= self.take();
        if self.value > inf * self.size as f64 * 10000.0 { self.value / self.size as f64 } else { inf }
    }

    fn resize(&mut self, size: usize) {
        while self.size > size {
            self.value -= self.take();
            self.size -= 1;
        }
        if self.size < size {
            let current = if self.size > 0 { self.value / self.size as f64 } else { 0.0 };
            for _ in self.size..size {
                self.value += current;
                self.put(current);
            }
            self.size = size;
        }
    }

    fn clear(&mut self) {
        self.value = 0.0;
        self.data.fill(0.0);
    }
}

/// Lo que se dibuja, en dB por banda.
#[derive(Clone, Default, PartialEq)]
pub struct Levels {
    pub peak: Vec<f64>,
    pub hold: Vec<f64>,
    pub avrg: Vec<f64>,
}

pub struct Meters {
    peak: Vec<Meter>,
    avrg: Vec<Averager>,
}

impl Meters {
    pub fn new(bands: usize) -> Meters {
        Meters { peak: vec![Meter::REST; bands], avrg: vec![Averager::new(); bands] }
    }

    pub fn reset(&mut self) {
        self.peak.fill(Meter::REST);
        self.avrg.iter_mut().for_each(Averager::clear);
    }

    /// Display::poll: cada `POLL_MS`, con lo que juntaron los filtros desde la última vez.
    pub fn poll(&mut self, f: &mut Filters, s: &[i32; COUNT]) -> Levels {
        f.clear = true;
        let scale = 1.0 / f.counter as f64;
        let edge = ((LN_10 / 20.0) * INF_EDGE).exp();
        let inf = edge * edge;
        let size = (s[AVRG_TIME] as u32 / POLL_MS) as usize;
        let n = self.peak.len();
        let slope = 10.0 / n as f64 * s[AVRG_SLOPE] as f64;
        let outset = 6.0 - 0.5 * n as f64 * slope;
        let mut out = Levels::default();
        for i in 0..n {
            self.peak[i].tick(0.5 * g2db(f.peak[i + 1] as f64 + inf), s);
            let av = g2db(self.avrg[i].tick(f.sum[i + 1] as f64 * scale, inf, size));
            out.peak.push(self.peak[i].peak);
            out.hold.push(self.peak[i].hold);
            out.avrg.push(0.5 * (outset + av + slope * i as f64));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(p: Preset) -> [i32; COUNT] {
        std::array::from_fn(|i| if i < IN_PRESET { p[i] } else { COLORS[i - IN_PRESET] as i32 })
    }

    fn run(freq: f64, rate: u32, bpo: usize, channel: i32, seconds: f64) -> (Filters, Levels) {
        let mut f = Filters::new(rate, bpo);
        let mut m = Meters::new(f.bands);
        let mut s = settings(default_preset());
        s[AVRG_TIME] = 500;
        let per_poll = (rate * POLL_MS / 1000) as usize;
        let tone: Vec<[f32; 2]> =
            (0..(rate as f64 * seconds) as usize).map(|i| [(2.0 * PI * freq * i as f64 / rate as f64).sin() as f32, 0.0]).collect();
        let mut l = Levels::default();
        for c in tone.chunks(per_poll) {
            f.process(c, channel);
            l = m.poll(&mut f, &s);
        }
        (f, l)
    }

    #[test]
    fn a_full_scale_tone_reads_zero_db_in_its_band() {
        for rate in [44100, 48000, 96000, 192000] {
            for bpo in 0..3 {
                for freq in [62.5, 1000.0, 8000.0] {
                    let (f, l) = run(freq, rate, bpo, 0, 2.0);
                    assert!(f.bands < MAX_BANDS && f.freq_max < rate as f64 / 2.0);
                    let step = (f.freq_max / f.freq_min).ln() / (f.bands - 1) as f64;
                    let want = ((freq / f.freq_min).ln() / step).round() as usize;
                    let top = (0..f.bands).max_by(|&a, &b| l.avrg[a].total_cmp(&l.avrg[b])).unwrap();
                    assert!(top.abs_diff(want) <= 1, "{freq} Hz a {rate}: banda {top}, no {want}");
                    assert!(l.avrg[top].abs() < 1.5 && l.peak[top].abs() < 1.5, "{freq} Hz a {rate}: {} {}", l.avrg[top], l.peak[top]);
                    assert!(l.avrg[f.bands - 1] < -20.0 && l.avrg[0] < -20.0);
                }
            }
        }
    }

    #[test]
    fn channels() {
        let level = |ch| run(1000.0, 48000, 2, ch, 1.0).1.avrg.into_iter().fold(f64::MIN, f64::max);
        let left = level(0);
        assert!(level(1) < -90.0); // el tono va solo por la izquierda
        assert!((level(2) - (left - 3.0)).abs() < 0.1); // ambos: la mitad de la energía
        assert!((level(3) - (left - 6.0)).abs() < 0.1); // mezcla: la mitad de la amplitud
    }

    #[test]
    fn meters_fall_at_their_speed() {
        let mut s = settings(default_preset());
        (s[PEAK_DECAY], s[HOLD_TIME], s[HOLD_DECAY]) = (20, 480, 5);
        let mut m = Meter::REST;
        m.tick(0.0, &s);
        (0..100).for_each(|_| m.tick(-150.0, &s)); // 4,8 s
        assert!((m.peak + 96.0).abs() < 1e-6, "{}", m.peak);
        assert!((m.hold + 5.0 * (4.8 - 0.48)).abs() < 1e-6, "{}", m.hold);
    }

    #[test]
    fn average_changes_length_without_jumping() {
        let mut a = Averager::new();
        for size in [10, 200, 416, 3, 9999, 50] {
            for _ in 0..500 {
                let v = a.tick(2.0, 1e-20, size);
                assert!(size == 10 || (v - 2.0).abs() < 1e-9, "{size}: {v}");
            }
        }
        a.clear();
        assert_eq!(a.tick(0.0, 1e-20, 50), 1e-20);
    }
}
