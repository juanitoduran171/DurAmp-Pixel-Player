//! Ecualizador de 10 bandas (filtros "peaking" RBJ) + preamplificador + balance.
//! Traducción de EqProcessor.java. La pantalla cambia los ajustes y el audio los toma al vuelo.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};

pub const BANDS: usize = 10;
pub const FREQS: [u32; BANDS] = [60, 170, 310, 600, 1000, 3000, 6000, 12000, 14000, 16000];
pub const MAX_DB: f32 = 12.0;
const Q: f64 = 1.41; // ~1 octava

#[derive(Default)]
pub struct EqSettings {
    enabled: AtomicBool,
    gains: [AtomicU32; BANDS],
    preamp: AtomicU32,
    balance: AtomicU32,
    version: AtomicU32,
}

impl EqSettings {
    pub fn enabled(&self) -> bool {
        self.enabled.load(Relaxed)
    }
    pub fn gain(&self, band: usize) -> f32 {
        f32::from_bits(self.gains[band].load(Relaxed))
    }
    pub fn preamp(&self) -> f32 {
        f32::from_bits(self.preamp.load(Relaxed))
    }
    /// -1 (izquierda) .. +1 (derecha)
    pub fn balance(&self) -> f32 {
        f32::from_bits(self.balance.load(Relaxed))
    }
    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Relaxed);
        self.version.fetch_add(1, Release);
    }
    pub fn set_gain(&self, band: usize, db: f32) {
        self.gains[band].store(db.clamp(-MAX_DB, MAX_DB).to_bits(), Relaxed);
        self.version.fetch_add(1, Release);
    }
    pub fn set_preamp(&self, db: f32) {
        self.preamp.store(db.clamp(-MAX_DB, MAX_DB).to_bits(), Relaxed);
        self.version.fetch_add(1, Release);
    }
    pub fn set_balance(&self, b: f32) {
        self.balance.store(b.clamp(-1.0, 1.0).to_bits(), Relaxed);
        self.version.fetch_add(1, Release);
    }
}

#[derive(Clone, Copy, Default)]
struct Band {
    active: bool,
    b: [f64; 3],
    a: [f64; 2],
    x: [[f64; 2]; 2], // [canal][retardo]
    y: [[f64; 2]; 2],
}

pub struct EqFilter {
    rate: f64,
    seen: Option<u32>,
    on: bool,
    pre: f64,
    side: [f64; 2],
    bands: [Band; BANDS],
}

impl EqFilter {
    pub fn new(rate: u32) -> Self {
        EqFilter { rate: rate as f64, seen: None, on: false, pre: 1.0, side: [1.0; 2], bands: Default::default() }
    }

    /// Toma los ajustes nuevos, si los hay. Se llama una vez por bloque.
    pub fn refresh(&mut self, s: &EqSettings) {
        let v = s.version.load(Acquire);
        if self.seen == Some(v) {
            return;
        }
        self.seen = Some(v);
        self.on = s.enabled();
        self.pre = if self.on { 10f64.powf(s.preamp() as f64 / 20.0) } else { 1.0 };
        let bal = s.balance() as f64;
        self.side = [if bal > 0.0 { 1.0 - bal } else { 1.0 }, if bal < 0.0 { 1.0 + bal } else { 1.0 }];
        for (i, band) in self.bands.iter_mut().enumerate() {
            let db = s.gain(i) as f64;
            let was = band.active;
            band.active = self.on && db.abs() > 0.05 && (FREQS[i] as f64) < self.rate * 0.45;
            if !band.active {
                continue;
            }
            if !was {
                band.x = Default::default();
                band.y = Default::default();
            }
            let a = 10f64.powf(db / 40.0);
            let w0 = 2.0 * std::f64::consts::PI * FREQS[i] as f64 / self.rate;
            let (alpha, cos) = (w0.sin() / (2.0 * Q), w0.cos());
            let a0 = 1.0 + alpha / a;
            band.b = [(1.0 + alpha * a) / a0, -2.0 * cos / a0, (1.0 - alpha * a) / a0];
            band.a = [-2.0 * cos / a0, (1.0 - alpha / a) / a0];
        }
    }

    pub fn process(&mut self, frame: [f32; 2]) -> [f32; 2] {
        let mut out = [0f32; 2];
        for ch in 0..2 {
            let mut s = frame[ch] as f64;
            if self.on {
                s *= self.pre;
                for b in self.bands.iter_mut().filter(|b| b.active) {
                    let (x, y) = (&mut b.x[ch], &mut b.y[ch]);
                    let r = b.b[0] * s + b.b[1] * x[0] + b.b[2] * x[1] - b.a[0] * y[0] - b.a[1] * y[1];
                    *x = [s, x[0]];
                    *y = [r, y[0]];
                    s = r;
                }
            }
            out[ch] = (s * self.side[ch]) as f32;
        }
        out
    }
}

/// Valores en dB (60 Hz … 16 kHz): (español, inglés, bandas).
pub const PRESETS: [(&str, &str, [f32; BANDS]); 14] = [
    ("Plano", "Flat", [0.0; 10]),
    ("Bajos", "Bass", [9.6, 9.6, 9.6, 5.6, 1.6, -4.0, -8.0, -10.4, -11.2, -11.2]),
    ("Bajos y agudos", "Bass and treble", [7.2, 5.6, 0.0, -7.2, -4.8, 1.6, 8.0, 11.2, 12.0, 12.0]),
    ("Agudos", "Treble", [-9.6, -9.6, -9.6, -4.0, 2.4, 11.2, 12.0, 12.0, 12.0, 12.0]),
    ("Clásica", "Classical", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -7.2, -7.2, -7.2, -9.6]),
    ("Club", "Club", [0.0, 0.0, 8.0, 5.6, 5.6, 5.6, 3.2, 0.0, 0.0, 0.0]),
    ("Dance", "Dance", [9.6, 7.2, 2.4, 0.0, 0.0, -5.6, -7.2, -7.2, 0.0, 0.0]),
    ("Fiesta", "Party", [7.2, 7.2, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 7.2, 7.2]),
    ("Pop", "Pop", [-1.6, 4.8, 7.2, 8.0, 5.6, 0.0, -2.4, -2.4, -1.6, -1.6]),
    ("Reggae", "Reggae", [0.0, 0.0, 0.0, -5.6, 0.0, 6.4, 6.4, 0.0, 0.0, 0.0]),
    ("Rock", "Rock", [8.0, 4.8, -5.6, -8.0, -3.2, 4.0, 8.8, 11.2, 11.2, 11.2]),
    ("Ska", "Ska", [-2.4, -4.8, -4.0, 0.0, 4.0, 5.6, 8.8, 9.6, 11.2, 9.6]),
    ("Suave", "Soft", [4.8, 1.6, 0.0, -2.4, 0.0, 4.0, 8.0, 9.6, 11.2, 12.0]),
    ("Techno", "Techno", [8.0, 5.6, 0.0, -5.6, -4.8, 0.0, 8.0, 9.6, 9.6, 8.8]),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Ganancia medida (dB) de un seno de `freq` al pasar por el filtro.
    fn measure(s: &EqSettings, freq: f64) -> f64 {
        let mut f = EqFilter::new(48000);
        f.refresh(s);
        let (mut i, mut o) = (0.0, 0.0);
        for n in 0..48000 {
            let x = (2.0 * std::f64::consts::PI * freq * n as f64 / 48000.0).sin() as f32 * 0.1;
            let y = f.process([x, x])[0];
            if n > 24000 {
                i += (x * x) as f64;
                o += (y * y) as f64;
            }
        }
        10.0 * (o / i).log10()
    }

    #[test]
    fn band_gain_reaches_its_setting() {
        let s = EqSettings::default();
        s.set_enabled(true);
        s.set_gain(4, 12.0);
        assert!((measure(&s, 1000.0) - 12.0).abs() < 0.1);
        assert!(measure(&s, 60.0).abs() < 0.2);
        s.set_preamp(-6.0);
        assert!((measure(&s, 1000.0) - 6.0).abs() < 0.1);
    }

    #[test]
    fn disabled_eq_is_transparent_but_balance_works() {
        let s = EqSettings::default();
        s.set_gain(4, 12.0);
        s.set_balance(1.0);
        let mut f = EqFilter::new(44100);
        f.refresh(&s);
        assert_eq!(f.process([0.5, -0.25]), [0.0, -0.25]);
    }
}
