//! Motor de audio: un hilo decodifica (symphonia) y remuestrea hacia un búfer de ~1 s, y la salida
//! de Windows (cpal/WASAPI) lo consume aplicando EQ, balance y volumen. El paso de una canción a la
//! siguiente ocurre dentro del búfer, sin silencios.

use crate::eq::{EqFilter, EqSettings};
use crate::vis::Tap;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CodecRegistry, DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::{Time, TimeBase};
use windows_sys::Win32::System::Threading::{
    AvSetMmThreadCharacteristicsW, GetCurrentThread, GetThreadPriority, SetThreadPriority, THREAD_PRIORITY_HIGHEST, THREAD_PRIORITY_TIME_CRITICAL,
};

type Frame = [f32; 2];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Info {
    pub channels: u32,
    pub rate: u32,
    pub duration_ms: Option<u64>,
}

#[derive(Debug, PartialEq)]
pub enum Event {
    /// Empezó a oírse esta canción (por sí sola, al terminar la anterior).
    Started(u64),
    /// No se pudo abrir o decodificar.
    Failed(u64, String),
    /// Terminó la última.
    Ended,
}

struct Mark {
    at: u64, // cuadro del búfer en que empieza
    base_ms: u64,
    id: u64,
    info: Info,
    /// Otra vuelta de la repetición A-B: no es una canción nueva
    again: bool,
}

#[derive(Default)]
struct Buf {
    /// Cambia con cada orden del usuario: lo que se decodificó para una orden anterior se descarta.
    gen: u64,
    q: VecDeque<Frame>,
    played: u64,
    written: u64,
    cur: Option<Mark>,
    marks: VecDeque<Mark>,
    events: Vec<(u64, Event)>,
    flushed: bool,
    rate: u32,
}

impl Buf {
    fn flush(&mut self, cur: Option<Mark>) {
        self.q.clear();
        self.marks.clear();
        self.played = 0;
        self.written = 0;
        self.cur = cur;
        self.flushed = true;
    }
    fn position(&self) -> u64 {
        self.cur.as_ref().map_or(0, |m| m.base_ms + (self.played - m.at) * 1000 / self.rate.max(1) as u64)
    }
}

struct Shared {
    buf: Mutex<Buf>,
    playing: AtomicBool,
    volume: AtomicU32,
    eq: Arc<EqSettings>,
    tap: Mutex<Tap>,
    /// Lo que va sonando, en estéreo y sin EQ ni volumen, para el analizador
    ana: Mutex<Vec<Frame>>,
    ana_on: AtomicBool,
    /// (después de cuál, id, archivo)
    next: Mutex<Option<(u64, u64, PathBuf)>>,
    /// Repetición A-B: canción, inicio y final en ms
    ab: Mutex<Option<(u64, u64, u64)>>,
    device_lost: AtomicBool,
}

/// Lo que Windows tiene ya entregado. Con el mínimo (~20 ms), abrir un programa pesado cortaba el sonido; con más, el
/// volumen y la pausa tardarían en notarse.
const OUTPUT_MS: u32 = 100;
/// Segundos decodificados por adelantado: aguanta un disco ocupado
const AHEAD: usize = 3;

/// Si nadie lo recoge, lo que se guarda para el analizador (~1 s)
const ANA_MAX: usize = 1 << 16;

/// Cuadros que se suavizan a cada lado del salto de B a A, para que no chasquee
const SEAM: usize = 144;

#[derive(Clone, Copy, PartialEq)]
enum How {
    /// Reemplaza lo que suena
    Now,
    /// A continuación, como otra canción
    Next,
    /// A continuación, otra vuelta de la misma
    Again,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// `Buf` tomado por un hilo que no es el del sonido.
struct Held<'a> {
    // Se suelta antes de devolver la prioridad
    buf: std::mem::ManuallyDrop<MutexGuard<'a, Buf>>,
    before: i32,
}

impl Shared {
    /// Toma `buf` con prioridad máxima mientras lo tenga. Sin esto, con el PC ocupado Windows puede dejar en pausa a la
    /// ventana justo con el candado cogido, y el sonido se corta esperándola.
    fn hold(&self) -> Held<'_> {
        unsafe {
            let before = GetThreadPriority(GetCurrentThread());
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
            Held { buf: std::mem::ManuallyDrop::new(lock(&self.buf)), before }
        }
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        unsafe {
            std::mem::ManuallyDrop::drop(&mut self.buf);
            SetThreadPriority(GetCurrentThread(), self.before);
        }
    }
}

impl std::ops::Deref for Held<'_> {
    type Target = Buf;
    fn deref(&self) -> &Buf {
        &self.buf
    }
}

impl std::ops::DerefMut for Held<'_> {
    fn deref_mut(&mut self) -> &mut Buf {
        &mut self.buf
    }
}

enum Cmd {
    Load { gen: u64, id: u64, path: PathBuf, at_ms: u64 },
    Stop,
}

pub struct Audio {
    sh: Arc<Shared>,
    tx: Sender<Cmd>,
}

impl Audio {
    pub fn new(eq: Arc<EqSettings>) -> Audio {
        let sh = Arc::new(Shared {
            buf: Mutex::new(Buf { rate: 48000, q: VecDeque::with_capacity(1 << 18), ..Default::default() }),
            playing: AtomicBool::new(false),
            volume: AtomicU32::new(1f32.to_bits()),
            eq,
            tap: Mutex::new(Tap::new()),
            next: Mutex::new(None),
            ana: Mutex::default(),
            ana_on: AtomicBool::new(false),
            ab: Mutex::new(None),
            device_lost: AtomicBool::new(false),
        });
        let (tx, rx) = channel();
        let s = sh.clone();
        std::thread::Builder::new().name("audio".into()).spawn(move || Engine::new(s, rx).run()).expect("hilo de audio");
        Audio { sh, tx }
    }

    /// Carga una canción en la posición dada. También sirve para saltar dentro de la misma.
    pub fn load(&self, id: u64, path: &Path, at_ms: u64) {
        let mut b = self.sh.hold();
        b.gen += 1;
        b.events.clear();
        // Si es un salto, los datos de la canción siguen visibles mientras se busca la posición
        let info = b.cur.as_ref().filter(|m| m.id == id).map_or(Info::default(), |m| m.info);
        b.flush(Some(Mark { at: 0, base_ms: at_ms, id, info, again: false }));
        let _ = self.tx.send(Cmd::Load { gen: b.gen, id, path: path.into(), at_ms });
    }

    pub fn stop(&self) {
        self.set_playing(false);
        let mut b = self.sh.hold();
        b.gen += 1;
        b.events.clear();
        b.flush(None);
        let _ = self.tx.send(Cmd::Stop);
    }

    pub fn set_playing(&self, on: bool) {
        self.sh.playing.store(on, Relaxed);
    }

    /// Qué canción sigue a `after`; se empieza a decodificar antes de que termine.
    pub fn set_next(&self, after: u64, next: Option<(u64, PathBuf)>) {
        *lock(&self.sh.next) = next.map(|(id, p)| (after, id, p));
    }

    /// Repite entre dos momentos (ms) de una canción. Vale para lo que se decodifique desde ahora:
    /// después hay que llamar a `load`.
    pub fn set_ab(&self, ab: Option<(u64, u64, u64)>) {
        *lock(&self.sh.ab) = ab;
    }

    /// 0..1, lineal en la pantalla; al oído se aplica al cuadrado.
    pub fn set_volume(&self, v: f32) {
        self.sh.volume.store((v * v).to_bits(), Relaxed);
    }

    pub fn position_ms(&self) -> u64 {
        self.sh.hold().position()
    }

    pub fn info(&self) -> Option<Info> {
        self.sh.hold().cur.as_ref().map(|m| m.info)
    }

    pub fn events(&self) -> Vec<Event> {
        let mut b = self.sh.hold();
        let gen = b.gen;
        b.events.drain(..).filter(|e| e.0 == gen).map(|e| e.1).collect()
    }

    pub fn set_analyzing(&self, on: bool) {
        if self.sh.ana_on.swap(on, Relaxed) != on {
            let mut a = lock(&self.sh.ana);
            a.clear();
            a.reserve(ANA_MAX);
        }
    }

    /// Pasa a `out` lo que sonó desde la última vez y devuelve la frecuencia de muestreo.
    pub fn take_analyzed(&self, out: &mut Vec<Frame>) -> u32 {
        let (rate, delay) = {
            let t = lock(&self.sh.tap);
            (t.rate, t.delay)
        };
        // Lo último todavía no se oye
        let mut a = lock(&self.sh.ana);
        let ready = a.len().saturating_sub(delay);
        out.extend(a.drain(..ready));
        rate
    }

    /// Copia lo que está sonando para el visualizador y devuelve la frecuencia de muestreo.
    pub fn read_tap(&self, out: &mut [f32; crate::vis::N]) -> Option<u32> {
        let t = lock(&self.sh.tap);
        t.read(out).then_some(t.rate)
    }
}

// ---------------------------------------------------------------- salida

/// Estado propio de la salida de audio.
struct Output {
    sh: Arc<Shared>,
    eq: EqFilter,
    fade: f32, // 0..1, evita chasquidos al pausar, seguir o saltar
    fade_step: f32,
    vol: f32,
    frames: Vec<Frame>,
}

impl Output {
    fn new(sh: Arc<Shared>, rate: u32) -> Self {
        let vol = f32::from_bits(sh.volume.load(Relaxed));
        Output { eq: EqFilter::new(rate), sh, fade: 0.0, fade_step: 1.0 / (rate as f32 * 0.008), vol, frames: Vec::with_capacity(8192) }
    }

    /// Prepara `n` cuadros en `self.frames`.
    fn fill(&mut self, n: usize) {
        let playing = self.sh.playing.load(Relaxed);
        self.frames.clear();
        {
            let mut b = lock(&self.sh.buf);
            if std::mem::take(&mut b.flushed) {
                self.fade = 0.0;
            }
            for _ in 0..n {
                if !playing && self.fade <= 0.0 {
                    break;
                }
                let Some(f) = b.q.pop_front() else {
                    self.fade = 0.0;
                    break;
                };
                b.played += 1;
                self.fade = (self.fade + if playing { self.fade_step } else { -self.fade_step }).clamp(0.0, 1.0);
                self.frames.push([f[0] * self.fade, f[1] * self.fade]);
            }
            while b.marks.front().is_some_and(|m| m.at <= b.played) {
                let m = b.marks.pop_front().unwrap();
                if !m.again {
                    let e = (b.gen, Event::Started(m.id));
                    b.events.push(e);
                }
                b.cur = Some(m);
            }
        }
        if self.sh.ana_on.load(Relaxed) {
            // El sonido no espera a nadie: si la ventana lo está leyendo, este trozo no se dibuja
            if let Ok(mut a) = self.sh.ana.try_lock() {
                if a.len() + self.frames.len() <= ANA_MAX {
                    a.extend_from_slice(&self.frames);
                }
            }
        }
        self.eq.refresh(&self.sh.eq);
        let target = f32::from_bits(self.sh.volume.load(Relaxed));
        let mut tap = self.sh.tap.try_lock().ok();
        for f in &mut self.frames {
            let s = self.eq.process(*f);
            if let Some(t) = &mut tap {
                t.push((s[0] + s[1]) * 0.5);
            }
            self.vol += (target - self.vol) * 0.003;
            *f = [(s[0] * self.vol).clamp(-1.0, 1.0), (s[1] * self.vol).clamp(-1.0, 1.0)];
        }
        drop(tap);
        self.frames.resize(n, [0.0; 2]);
    }
}

/// Windows trata este hilo como audio profesional: pasa delante de los demás programas.
fn boost() {
    let task: Vec<u16> = "Pro Audio\0".encode_utf16().collect();
    unsafe { AvSetMmThreadCharacteristicsW(task.as_ptr(), &mut 0) };
}

/// Lo que más tardó en llegar una entrega de sonido, en ms: si pasa de lo que tenía Windows, se oyó un corte
#[cfg(test)]
static WORST: AtomicU32 = AtomicU32::new(0);

fn open_stream(sh: &Arc<Shared>, buffer_ms: u32) -> Result<(cpal::Stream, u32, String), String> {
    let dev = cpal::default_host().default_output_device().ok_or("sin salida de audio")?;
    let name = dev.name().unwrap_or_default();
    let cfg = dev.default_output_config().map_err(|e| e.to_string())?;
    let (rate, ch) = (cfg.sample_rate().0, cfg.channels() as usize);
    let mut config = cfg.config();
    let buffer = rate * buffer_ms / 1000;
    config.buffer_size = cpal::BufferSize::Fixed(buffer);
    {
        let mut t = lock(&sh.tap);
        (t.rate, t.delay) = (rate, buffer as usize);
    }
    let mut boosted = false;
    #[cfg(test)]
    let mut last = Instant::now();
    let mut out = Output::new(sh.clone(), rate);
    let lost = sh.clone();
    let on_err = move |_| lost.device_lost.store(true, Relaxed);
    macro_rules! build {
        ($t:ty, $conv:expr) => {
            dev.build_output_stream(
                &config,
                move |data: &mut [$t], _: &cpal::OutputCallbackInfo| {
                    if !std::mem::replace(&mut boosted, true) {
                        boost();
                    }
                    #[cfg(test)]
                    WORST.fetch_max(std::mem::replace(&mut last, Instant::now()).elapsed().as_millis() as u32, Relaxed);
                    out.fill(data.len() / ch);
                    for (d, f) in data.chunks_mut(ch).zip(&out.frames) {
                        if ch == 1 {
                            d[0] = $conv((f[0] + f[1]) * 0.5);
                            continue;
                        }
                        for (i, s) in d.iter_mut().enumerate() {
                            *s = $conv(if i < 2 { f[i] } else { 0.0 });
                        }
                    }
                },
                on_err,
                None,
            )
        };
    }
    let stream = match cfg.sample_format() {
        cpal::SampleFormat::F32 => build!(f32, |x: f32| x),
        cpal::SampleFormat::I16 => build!(i16, |x: f32| (x * 32767.0) as i16),
        cpal::SampleFormat::I32 => build!(i32, |x: f32| (x as f64 * 2147483647.0) as i32),
        f => return Err(format!("formato de salida no admitido: {f}")),
    }
    .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((stream, rate, name))
}

// ---------------------------------------------------------------- hilo decodificador

struct Engine {
    sh: Arc<Shared>,
    rx: Receiver<Cmd>,
    stream: Option<(cpal::Stream, u32, String)>,
    checked: Instant,
    dec: Option<Source>,
    gen: u64,
    id: u64,
    path: PathBuf,
    eof: bool,
    ended: bool,
}

impl Engine {
    fn new(sh: Arc<Shared>, rx: Receiver<Cmd>) -> Self {
        Engine { sh, rx, stream: None, checked: Instant::now(), dec: None, gen: 0, id: 0, path: PathBuf::new(), eof: false, ended: true }
    }

    fn run(mut self) {
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
        self.open_device();
        let mut out = Vec::new();
        loop {
            let buffered = self.sh.hold().q.len();
            let busy = self.stream.is_some() && self.dec.is_some() && buffered < self.rate() as usize * AHEAD;
            let cmd = if busy {
                match self.rx.try_recv() {
                    Err(TryRecvError::Disconnected) => return,
                    r => r.ok(),
                }
            } else {
                match self.rx.recv_timeout(Duration::from_millis(20)) {
                    Err(RecvTimeoutError::Disconnected) => return,
                    r => r.ok(),
                }
            };
            match cmd {
                Some(Cmd::Load { gen, id, path, at_ms }) => {
                    (self.gen, self.id, self.path) = (gen, id, path);
                    self.ended = false;
                    // Al arrastrar la barra llegan varias órdenes seguidas: solo importa la última
                    if self.sh.hold().gen == gen {
                        self.open(at_ms, How::Now);
                    }
                    continue;
                }
                Some(Cmd::Stop) => {
                    self.dec = None;
                    self.eof = false;
                    self.ended = true;
                    continue;
                }
                None => {}
            }
            self.watch_device();
            if busy {
                self.decode(&mut out);
            } else if self.eof && !self.ended {
                self.at_end(buffered);
            }
        }
    }

    fn rate(&self) -> u32 {
        self.stream.as_ref().map_or(48000, |s| s.1)
    }

    fn open_device(&mut self) {
        self.stream = None;
        self.sh.device_lost.store(false, Relaxed);
        self.stream = open_stream(&self.sh, OUTPUT_MS).ok();
        self.checked = Instant::now();
    }

    /// Audífonos desconectados o cambio de la salida predeterminada: se sigue en la nueva.
    fn watch_device(&mut self) {
        let lost = self.sh.device_lost.load(Relaxed);
        if !lost && self.checked.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.checked = Instant::now();
        let now = cpal::default_host().default_output_device().and_then(|d| d.name().ok());
        if !lost && self.stream.as_ref().map(|s| &s.2) == now.as_ref() {
            return;
        }
        if now.is_none() && self.stream.is_none() {
            return;
        }
        let old = self.sh.hold().rate;
        self.open_device();
        if self.stream.is_some() && self.rate() != old {
            // Lo que hay en el búfer está a otra frecuencia: se vuelve a decodificar desde aquí
            let (pos, cur) = {
                let b = self.sh.hold();
                (b.position(), b.cur.as_ref().map(|m| m.id))
            };
            if self.ended || cur.is_none() {
                self.sh.hold().rate = self.rate();
            } else if cur == Some(self.id) {
                self.open(pos, How::Now);
            } else {
                // Ya se estaba decodificando la siguiente: se pasa directo a ella
                self.open(0, How::Now);
                let mut b = self.sh.hold();
                if b.gen == self.gen {
                    let e = (self.gen, Event::Started(self.id));
                    b.events.push(e);
                }
            }
        }
    }

    /// Abre `self.path`.
    fn open(&mut self, at_ms: u64, how: How) {
        self.eof = false;
        self.dec = None;
        let rate = self.rate();
        match Source::open(&self.path, rate, at_ms) {
            Ok(mut src) => {
                let mut b = self.sh.hold();
                if b.gen != self.gen {
                    return;
                }
                let info = src.info;
                if how == How::Now {
                    b.rate = rate;
                    b.flush(Some(Mark { at: 0, base_ms: at_ms, id: self.id, info, again: false }));
                } else {
                    let at = b.written;
                    b.marks.push_back(Mark { at, base_ms: at_ms, id: self.id, info, again: how == How::Again });
                    src.fade_in = if how == How::Again { SEAM } else { 0 };
                }
                self.dec = Some(src);
            }
            Err(e) => self.fail(e),
        }
    }

    fn fail(&mut self, e: String) {
        self.dec = None;
        self.eof = false;
        self.ended = true;
        self.sh.hold().events.push((self.gen, Event::Failed(self.id, e)));
    }

    fn decode(&mut self, out: &mut Vec<Frame>) {
        out.clear();
        let ab = lock(&self.sh.ab).filter(|ab| ab.0 == self.id);
        let end = ab.map(|ab| ab.2 * self.rate() as u64 / 1000);
        let src = self.dec.as_mut().unwrap();
        let more = src.read(out);
        // Llegó a B (o al final del archivo, si B quedó muy cerca)
        let mut again = false;
        if let Some(end) = end.filter(|&e| src.pos <= e) {
            again = src.pos + out.len() as u64 >= end;
            if again {
                out.truncate((end - src.pos) as usize);
            }
            again |= !more && src.produced > 0;
        }
        src.pos += out.len() as u64;
        let faded = src.fade_in.min(out.len());
        for f in &mut out[..faded] {
            let k = 1.0 - src.fade_in as f32 / SEAM as f32;
            *f = [f[0] * k, f[1] * k];
            src.fade_in -= 1;
        }
        {
            let mut b = self.sh.hold();
            if b.gen != self.gen {
                return;
            }
            b.q.extend(out.iter());
            b.written += out.len() as u64;
            if again {
                for (i, f) in b.q.iter_mut().rev().take(SEAM).enumerate() {
                    let k = i as f32 / SEAM as f32;
                    *f = [f[0] * k, f[1] * k];
                }
            }
        }
        if again {
            self.open(ab.unwrap().1, How::Again);
            return;
        }
        if !more {
            if self.dec.as_ref().unwrap().produced == 0 {
                self.fail(crate::tr("no se pudo decodificar", "could not be decoded").into());
                return;
            }
            self.dec = None;
            self.eof = true;
        }
    }

    fn at_end(&mut self, buffered: usize) {
        let next = {
            let mut n = lock(&self.sh.next);
            if n.as_ref().is_some_and(|n| n.0 == self.id) { n.take() } else { None }
        };
        if let Some((_, id, path)) = next {
            let prev = (std::mem::replace(&mut self.id, id), std::mem::replace(&mut self.path, path));
            self.open(0, How::Next);
            if self.dec.is_none() && self.ended {
                // Archivo dañado: la actual sigue sonando hasta el final mientras llega otra candidata
                (self.id, self.path) = prev;
                self.eof = true;
                self.ended = false;
            }
        } else if buffered == 0 {
            self.ended = true;
            self.sh.hold().events.push((self.gen, Event::Ended));
        }
    }
}

// ---------------------------------------------------------------- archivo → cuadros estéreo

struct Source {
    format: Box<dyn FormatReader>,
    dec: Box<dyn symphonia::core::codecs::Decoder>,
    track: u32,
    tb: TimeBase,
    /// Tras un salto, se descarta hasta este instante (en unidades de `tb`)
    skip_to: Option<u64>,
    sbuf: Option<(SampleBuffer<f32>, symphonia::core::audio::SignalSpec, u64)>,
    rs: Option<Resampler>,
    out_rate: u32,
    frames: Vec<Frame>,
    info: Info,
    produced: u64,
    /// Cuadro de la salida por el que va, contado desde el principio de la canción
    pos: u64,
    fade_in: usize,
}

fn codecs() -> &'static CodecRegistry {
    static R: std::sync::OnceLock<CodecRegistry> = std::sync::OnceLock::new();
    R.get_or_init(|| {
        let mut r = CodecRegistry::new();
        symphonia::default::register_enabled_codecs(&mut r);
        r.register_all::<symphonia_adapter_libopus::OpusDecoder>();
        r
    })
}

impl Source {
    fn open(path: &Path, out_rate: u32, at_ms: u64) -> Result<Source, String> {
        let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
        let mut hint = Hint::new();
        if let Some(e) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(e);
        }
        let mss = MediaSourceStream::new(Box::new(file), Default::default());
        let fo = FormatOptions { enable_gapless: true, ..Default::default() };
        let probed = symphonia::default::get_probe().format(&hint, mss, &fo, &MetadataOptions::default()).map_err(|e| e.to_string())?;
        let mut format = probed.format;
        let t = format
            .tracks()
            .iter()
            .find(|t| t.codec_params.codec != CODEC_TYPE_NULL && codecs().get_codec(t.codec_params.codec).is_some())
            .ok_or("sin audio compatible")?;
        let (track, p) = (t.id, t.codec_params.clone());
        let mut dec = codecs().make(&p, &DecoderOptions::default()).map_err(|e| e.to_string())?;
        let rate = p.sample_rate.unwrap_or(44100);
        let tb = p.time_base.unwrap_or(TimeBase::new(1, rate));
        let duration_ms = p.n_frames.map(|n| {
            let t = tb.calc_time(n);
            t.seconds * 1000 + (t.frac * 1000.0) as u64
        });
        let mut skip_to = None;
        if at_ms > 0 {
            let time = Time::new(at_ms / 1000, (at_ms % 1000) as f64 / 1000.0);
            let to = format.seek(SeekMode::Accurate, SeekTo::Time { time, track_id: Some(track) }).map_err(|e| e.to_string())?;
            dec.reset();
            skip_to = Some(to.required_ts);
        }
        let info = Info { channels: p.channels.map_or(2, |c| c.count() as u32), rate, duration_ms };
        Ok(Source { format, dec, track, tb, skip_to, sbuf: None, rs: None, out_rate, frames: Vec::new(), info, produced: 0, pos: at_ms * out_rate as u64 / 1000, fade_in: 0 })
    }

    /// Decodifica un paquete. Falso al llegar al final.
    fn read(&mut self, out: &mut Vec<Frame>) -> bool {
        loop {
            let pkt = match self.format.next_packet() {
                Ok(p) => p,
                Err(_) => {
                    // Fin del archivo (o corte): sale lo que retiene el remuestreador
                    if let Some(rs) = &mut self.rs {
                        rs.finish(out);
                    }
                    return false;
                }
            };
            if pkt.track_id() != self.track {
                continue;
            }
            let audio = match self.dec.decode(&pkt) {
                Ok(a) => a,
                Err(SymError::DecodeError(_) | SymError::IoError(_)) => continue, // paquete dañado: se salta
                Err(_) => return false,
            };
            let n = audio.frames();
            if n == 0 {
                continue;
            }
            let (spec, cap) = (*audio.spec(), audio.capacity() as u64);
            if !self.sbuf.as_ref().is_some_and(|s| s.1 == spec && s.2 >= cap) {
                self.sbuf = Some((SampleBuffer::new(cap, spec), spec, cap));
            }
            let sb = &mut self.sbuf.as_mut().unwrap().0;
            sb.copy_interleaved_ref(audio);
            let mut skip = 0;
            if let Some(ts) = self.skip_to {
                if pkt.ts() < ts {
                    let t = self.tb.calc_time(ts - pkt.ts());
                    skip = (((t.seconds as f64 + t.frac) * spec.rate as f64).round() as usize).min(n);
                }
                if skip < n {
                    self.skip_to = None;
                }
            }
            let ch = spec.channels.count();
            self.frames.clear();
            self.frames.extend(sb.samples().chunks_exact(ch).skip(skip).map(downmix));
            self.produced += self.frames.len() as u64;
            if spec.rate == self.out_rate {
                out.extend_from_slice(&self.frames);
            } else {
                let rs = match &mut self.rs {
                    Some(r) if r.from == spec.rate => r,
                    r => r.insert(Resampler::new(spec.rate, self.out_rate)),
                };
                rs.push(&self.frames, out);
            }
            return true;
        }
    }
}

fn downmix(s: &[f32]) -> Frame {
    match *s {
        [m] => [m, m],
        [l, r] => [l, r],
        [l, r, c] => [l * 0.6 + c * 0.4, r * 0.6 + c * 0.4],
        [l, r, bl, br] => [l * 0.6 + bl * 0.4, r * 0.6 + br * 0.4],
        // 5.1 y mayores: I, D, centro, graves, traseros
        [l, r, c, _, bl, br, ..] => [l * 0.42 + c * 0.29 + bl * 0.29, r * 0.42 + c * 0.29 + br * 0.29],
        [l, r, ..] => [l, r],
        [] => [0.0, 0.0],
    }
}

// ---------------------------------------------------------------- remuestreo

const PHASES: usize = 512;

/// Sinc con ventana Kaiser (64 cruces por lado), interpolando entre 512 fases.
struct Resampler {
    from: u32,
    step: f64,
    half: usize,
    table: Vec<f32>, // (PHASES + 1) filas de 2 * half
    hist: Vec<Frame>,
    pos: f64,
}

impl Resampler {
    fn new(from: u32, to: u32) -> Self {
        let scale = (to as f64 / from as f64).min(1.0);
        let half = (64.0 / scale).ceil() as usize;
        let fc = 0.955 * scale; // corte respecto a Nyquist de la entrada
        let bessel = |x: f64| {
            let (mut sum, mut term) = (1.0, 1.0);
            for k in 1..40 {
                term *= (x / 2.0 / k as f64).powi(2);
                sum += term;
            }
            sum
        };
        let beta = 9.0;
        let mut table = Vec::with_capacity((PHASES + 1) * 2 * half);
        for p in 0..=PHASES {
            let frac = p as f64 / PHASES as f64;
            let row: Vec<f64> = (0..2 * half)
                .map(|i| {
                    let x = i as f64 - (half - 1) as f64 - frac;
                    let w = 1.0 - (x / half as f64).powi(2);
                    if w <= 0.0 {
                        return 0.0;
                    }
                    let a = std::f64::consts::PI * x * fc;
                    let sinc = if a.abs() < 1e-9 { 1.0 } else { a.sin() / a };
                    sinc * bessel(beta * w.sqrt())
                })
                .collect();
            let sum: f64 = row.iter().sum(); // ganancia exacta de 1 en cada fase
            table.extend(row.iter().map(|v| (v / sum) as f32));
        }
        Resampler { from, step: from as f64 / to as f64, half, table, hist: vec![[0.0; 2]; half], pos: half as f64 }
    }

    fn push(&mut self, input: &[Frame], out: &mut Vec<Frame>) {
        self.hist.extend_from_slice(input);
        let n = 2 * self.half;
        while self.pos as usize + self.half < self.hist.len() {
            let i = self.pos as usize;
            let ph = (self.pos - i as f64) * PHASES as f64;
            let (p, t) = (ph as usize, ph.fract() as f32);
            let (a, b) = (&self.table[p * n..(p + 1) * n], &self.table[(p + 1) * n..(p + 2) * n]);
            let (mut l, mut r) = (0f32, 0f32);
            for ((h, a), b) in self.hist[i + 1 - self.half..=i + self.half].iter().zip(a).zip(b) {
                let k = a + (b - a) * t;
                l += h[0] * k;
                r += h[1] * k;
            }
            out.push([l, r]);
            self.pos += self.step;
        }
        let drop = (self.pos as usize).saturating_sub(self.half).min(self.hist.len());
        self.hist.drain(..drop);
        self.pos -= drop as f64;
    }

    fn finish(&mut self, out: &mut Vec<Frame>) {
        self.push(&vec![[0.0; 2]; self.half], out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    fn sine(freq: f64, rate: u32, n: usize) -> Vec<Frame> {
        (0..n).map(|i| [((2.0 * PI * freq * i as f64 / rate as f64).sin() * 0.5) as f32; 2]).collect()
    }

    fn wav(name: &str, rate: u32, frames: &[Frame]) -> PathBuf {
        let n = frames.len() as u32 * 4;
        let mut d = Vec::new();
        d.extend(b"RIFF");
        d.extend((36 + n).to_le_bytes());
        d.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
        d.extend(rate.to_le_bytes());
        d.extend((rate * 4).to_le_bytes());
        d.extend(b"\x04\0\x10\0data");
        d.extend(n.to_le_bytes());
        for f in frames {
            for s in f {
                d.extend(((s * 32767.0) as i16).to_le_bytes());
            }
        }
        let p = std::env::temp_dir().join(format!("duramp-{}-{name}.wav", std::process::id()));
        std::fs::write(&p, d).unwrap();
        p
    }

    #[test]
    fn resampler_is_accurate() {
        for (from, to) in [(44100, 48000), (48000, 44100), (96000, 48000), (22050, 48000)] {
            let mut rs = Resampler::new(from, to);
            let mut out = Vec::new();
            for c in sine(1000.0, from, from as usize).chunks(1152) {
                rs.push(c, &mut out);
            }
            rs.finish(&mut out);
            assert!((out.len() as i64 - to as i64).abs() <= 1, "{from}→{to}: {}", out.len());
            let want = sine(1000.0, to, to as usize);
            let err = (2000..to as usize - 2000).map(|i| (out[i][0] - want[i][0]).abs()).fold(0.0, f32::max);
            assert!(err < 1e-4, "{from}→{to}: error {err}");
        }
    }

    #[test]
    fn resampler_rejects_aliases() {
        let mut rs = Resampler::new(96000, 44100);
        let mut out = Vec::new();
        rs.push(&sine(30000.0, 96000, 96000), &mut out);
        let peak = out[2000..].iter().map(|f| f[0].abs()).fold(0.0, f32::max);
        assert!(peak < 1e-4, "{peak}");
    }

    #[test]
    fn decodes_and_seeks_wav() {
        let frames = sine(440.0, 48000, 96000);
        let p = wav("seek", 48000, &frames);
        let read = |at| decode_all(&p, at);
        let (info, all) = read(0);
        assert_eq!(info, Info { channels: 2, rate: 48000, duration_ms: Some(2000) });
        assert_eq!(all.len(), 96000);
        let (_, tail) = read(1500);
        assert_eq!(tail.len(), 24000);
        assert_eq!(tail[..], all[72000..]);
        std::fs::remove_file(p).unwrap();
    }

    /// Página Ogg con un solo paquete.
    fn ogg_page(out: &mut Vec<u8>, seq: u32, granule: u64, kind: u8, pkt: &[u8]) {
        let mut p = b"OggS\0".to_vec();
        p.push(kind);
        p.extend(granule.to_le_bytes());
        p.extend(7u32.to_le_bytes());
        p.extend(seq.to_le_bytes());
        p.extend([0; 4]);
        p.push((pkt.len() / 255 + 1) as u8);
        p.extend(vec![255; pkt.len() / 255]);
        p.push((pkt.len() % 255) as u8);
        p.extend(pkt);
        let mut crc = 0u32;
        for b in &p {
            crc ^= (*b as u32) << 24;
            for _ in 0..8 {
                crc = if crc >> 31 == 1 { crc << 1 ^ 0x04C11DB7 } else { crc << 1 };
            }
        }
        p[22..26].copy_from_slice(&crc.to_le_bytes());
        out.extend(p);
    }

    #[test]
    fn decodes_and_seeks_opus() {
        let mut f = Vec::new();
        ogg_page(&mut f, 0, 0, 2, b"OpusHead\x01\x02\x38\x01\x80\xBB\0\0\0\0\0");
        ogg_page(&mut f, 1, 0, 0, b"OpusTags\x04\0\0\0test\0\0\0\0");
        let tone = sine(1000.0, 48000, 960 * 100);
        unsafe {
            let mut err = 0;
            let enc = opusic_sys::opus_encoder_create(48000, 2, 2049, &mut err);
            assert_eq!(err, 0);
            for (i, c) in tone.chunks(960).enumerate() {
                let mut b = [0u8; 4000];
                let n = opusic_sys::opus_encode_float(enc, c.as_ptr().cast(), 960, b.as_mut_ptr(), 4000);
                assert!(n > 0);
                ogg_page(&mut f, i as u32 + 2, (i as u64 + 1) * 960, if i == 99 { 4 } else { 0 }, &b[..n as usize]);
            }
            opusic_sys::opus_encoder_destroy(enc);
        }
        let p = std::env::temp_dir().join(format!("duramp-{}.opus", std::process::id()));
        std::fs::write(&p, f).unwrap();
        let (all, tail) = (decode_all(&p, 0), decode_all(&p, 1000));
        assert!((all.1.len() as i64 - 96000).abs() <= 960, "{}", all.1.len());
        assert!((tail.1.len() as i64 - 48000).abs() <= 960, "{}", tail.1.len());
        assert!((rms(&all.1[4800..]) - 0.3535).abs() < 0.02, "{}", rms(&all.1[4800..]));
        std::fs::remove_file(p).unwrap();
    }

    fn decode_all(p: &Path, at: u64) -> (Info, Vec<Frame>) {
        let mut s = Source::open(p, 48000, at).unwrap();
        let mut out = Vec::new();
        while s.read(&mut out) {}
        (s.info, out)
    }

    fn rms(f: &[Frame]) -> f64 {
        (f.iter().map(|f| (f[0] as f64).powi(2)).sum::<f64>() / f.len() as f64).sqrt()
    }

    /// Con música propia: `DURAMP_MUSIC=carpeta cargo test real_files -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_files() {
        let dir = std::env::var_os("DURAMP_MUSIC").expect("DURAMP_MUSIC");
        for p in crate::tags::collect(vec![dir.into()]) {
            let t = crate::tags::read(&p).unwrap();
            let (info, all) = decode_all(&p, 0);
            let half = t.duration_ms / 2;
            let (_, tail) = decode_all(&p, half);
            println!("{:?} {info:?} {t:?} decodificado={} ms desde la mitad={} ms rms={:.3}",
                p.file_name().unwrap(), all.len() / 48, tail.len() / 48, rms(&all));
            assert!((all.len() as i64 / 48 - t.duration_ms as i64).abs() < 150);
            assert!((tail.len() as i64 / 48 - half as i64).abs() < 150);
            assert!(rms(&all) > 0.01);
        }
    }

    /// Motor completo sin tarjeta de sonido: la prueba consume el búfer como lo haría la salida.
    /// Con el sonido real, en silencio, y todos los núcleos ocupados por hilos con más prioridad que la ventana.
    #[test]
    #[ignore]
    fn keeps_sounding_under_load() {
        let p = wav("carga.wav", 44100, &sine(440.0, 44100, 44100 * 30));
        let a = Audio::new(Default::default());
        a.set_volume(0.0);
        a.load(1, &p, 0);
        a.set_playing(true);
        std::thread::sleep(Duration::from_millis(1000));
        WORST.store(0, Relaxed);
        let from = a.position_ms();
        let start = Instant::now();
        let end = start + Duration::from_secs(10);
        std::thread::scope(|s| {
            for _ in 0..std::thread::available_parallelism().unwrap().get() * 2 {
                s.spawn(|| {
                    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
                    while Instant::now() < end {
                        std::hint::black_box((0..10_000).map(|i| (i as f64).sqrt()).sum::<f64>());
                    }
                });
            }
            // Como la ventana, pero sin descanso
            s.spawn(|| {
                let mut out = [0.0; crate::vis::N];
                while Instant::now() < end {
                    a.read_tap(&mut out);
                    a.events();
                }
            });
        });
        let (worst, moved, real) = (WORST.load(Relaxed), a.position_ms() - from, start.elapsed().as_millis() as u64);
        println!("mayor espera entre entregas: {worst} ms de {OUTPUT_MS}; sonaron {moved} ms en {real} ms");
        assert!(worst < OUTPUT_MS);
        assert!(moved.abs_diff(real) < 60);
    }

    #[test]
    fn plays_two_songs_without_a_gap() {
        let tone = sine(480.0, 48000, 48000);
        let (a, b) = (wav("a", 48000, &tone[..30000]), wav("b", 48000, &tone[30000..]));
        let (got, ev, pos) = play(&a, 0, Some((1, 2, b.clone())), None, usize::MAX);
        assert_eq!(ev, [Event::Started(2), Event::Ended]);
        assert_eq!(got.len(), 48000);
        for i in 1000..48000 {
            assert!((got[i][0] - tone[i][0]).abs() < 1e-3, "cuadro {i}");
        }
        assert_eq!(pos, 375);
        std::fs::remove_file(a).unwrap();
        std::fs::remove_file(b).unwrap();
    }

    #[test]
    fn repeats_from_a_to_b() {
        for (rate, name) in [(48000, "ab48"), (44100, "ab44")] {
            // Rampa: cada momento de la canción tiene un valor distinto
            let ramp = |ms: f64| (ms / 4000.0) as f32;
            let frames: Vec<Frame> = (0..rate * 2).map(|i| [ramp(i as f64 * 1000.0 / rate as f64); 2]).collect();
            let p = wav(name, rate, &frames);
            // Empieza antes de A (300 ms) y se da dos vueltas y media de 500 a 1200 ms
            let (got, ev, pos) = play(&p, 300, None, Some((1, 500, 1200)), (900 + 700 + 350) * 48);
            assert_eq!(ev, []);
            assert!((849..=851).contains(&pos), "{pos}");
            for (i, f) in got.iter().enumerate() {
                let ms = i as f64 / 48.0;
                let lap = if ms < 900.0 { ms + 300.0 } else { (ms - 900.0) % 700.0 + 500.0 };
                let seam = ms > 890.0 && ((ms - 900.0).rem_euclid(700.0) < 4.0 || (ms - 900.0).rem_euclid(700.0) > 696.0);
                if ms > 20.0 && !seam {
                    assert!((f[0] - ramp(lap)).abs() < 2e-3, "{rate} Hz, {ms} ms: {} en vez de {}", f[0], ramp(lap));
                }
            }
            // Las uniones bajan a cero, sin saltos
            let jump = got[1000..].windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max);
            assert!(jump < 0.01, "{jump}");
            // B más allá del final: también da la vuelta. En otra canción no se aplica.
            assert_eq!(play(&p, 1500, None, Some((1, 1500, 2100)), 1200 * 48).1, []);
            assert_eq!(play(&p, 1500, None, Some((9, 500, 1200)), usize::MAX).1, [Event::Ended]);
            std::fs::remove_file(p).unwrap();
        }
    }

    fn play(a: &Path, at_ms: u64, next: Option<(u64, u64, PathBuf)>, ab: Option<(u64, u64, u64)>, max: usize) -> (Vec<Frame>, Vec<Event>, u64) {
        let sh = Arc::new(Shared {
            buf: Mutex::new(Buf { rate: 48000, ..Default::default() }),
            playing: AtomicBool::new(true),
            volume: AtomicU32::new(1f32.to_bits()),
            eq: Default::default(),
            tap: Mutex::new(Tap::new()),
            next: Mutex::new(next),
            ana: Mutex::default(),
            ana_on: AtomicBool::new(false),
            ab: Mutex::new(ab),
            device_lost: AtomicBool::new(false),
        });
        let (_tx, rx) = channel();
        let mut e = Engine::new(sh.clone(), rx);
        (e.id, e.path, e.ended) = (1, a.into(), false);
        e.open(at_ms, How::Now);
        let mut o = Output::new(sh.clone(), 48000);
        let (mut got, mut tmp) = (Vec::new(), Vec::new());
        while !e.ended && got.len() < max {
            let buffered = lock(&sh.buf).q.len(); // aparte: at_end también toma el candado
            if e.dec.is_some() { e.decode(&mut tmp) } else { e.at_end(buffered) }
            let n = lock(&sh.buf).q.len().min(480).min(max - got.len());
            o.fill(n);
            got.extend_from_slice(&o.frames);
        }
        let ev: Vec<Event> = lock(&sh.buf).events.drain(..).map(|e| e.1).collect();
        let pos = lock(&sh.buf).position();
        (got, ev, pos)
    }
}
