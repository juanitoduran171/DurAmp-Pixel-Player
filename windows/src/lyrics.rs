//! Letra y carátula de una canción. La letra sale de un .lrc con el mismo nombre junto al archivo o, si no
//! hay, de sus etiquetas; con marcas [mm:ss.xx] queda sincronizada. La carátula, del archivo o de la carpeta.

use crate::tags::fix_mojibake;
use image::RgbaImage;
use lofty::config::{ParseOptions, ParsingMode};
use lofty::file::{AudioFile, FileType, TaggedFile, TaggedFileExt};
use lofty::id3::v2::Frame;
use lofty::mpeg::MpegFile;
use lofty::picture::PictureType;
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey};
use std::io::{BufReader, Cursor, Read, Seek};
use std::path::Path;

/// Lado máximo de la carátula que se guarda en memoria
const COVER: u32 = 800;

#[derive(Debug, PartialEq)]
pub struct Lyrics {
    /// Momento (0 si no está sincronizada) y texto
    pub lines: Vec<(u64, String)>,
    pub synced: bool,
}

impl Lyrics {
    /// La línea que suena en `ms`; None antes de la primera.
    pub fn at(&self, ms: u64) -> Option<usize> {
        if !self.synced {
            return None;
        }
        self.lines.partition_point(|l| l.0 <= ms).checked_sub(1)
    }

    fn timed(mut lines: Vec<(u64, String)>) -> Option<Lyrics> {
        lines.sort_by_key(|l| l.0);
        (!lines.is_empty()).then_some(Lyrics { lines, synced: true })
    }
}

#[derive(Default)]
pub struct Found {
    pub album: String,
    pub lyrics: Option<Lyrics>,
    pub cover: Option<RgbaImage>,
}

/// Lee disco: se llama desde otro hilo.
pub fn load(p: &Path) -> Found {
    let mut out = Found { lyrics: sidecar(p), ..Found::default() };
    if let Some((file, sylt)) = open(p) {
        let (mut synced, mut plain, mut pics) = (None, None, Vec::new());
        for tag in file.primary_tag().into_iter().chain(file.tags()) {
            if out.album.is_empty() {
                out.album = tag.album().map(|a| fix_mojibake(a.trim())).unwrap_or_default();
            }
            pics.extend(tag.pictures());
            for i in tag.items() {
                let slot = match i.key() {
                    ItemKey::Lyrics => &mut plain,
                    ItemKey::Unknown(k) => match k.to_uppercase().as_str() {
                        "SYNCEDLYRICS" | "LRC" => &mut synced,
                        "UNSYNCEDLYRICS" | "UNSYNCED LYRICS" => &mut plain,
                        _ => continue,
                    },
                    _ => continue,
                };
                if let (None, Some(t)) = (&slot, i.value().text()) {
                    *slot = parse(&fix_mojibake(t));
                }
            }
        }
        out.lyrics = out.lyrics.or(sylt).or(synced).or(plain);
        pics.sort_by_key(|p| p.pic_type() != PictureType::CoverFront);
        out.cover = pics.iter().find_map(|p| decode(p.data()));
    }
    out.cover = out.cover.or_else(|| folder_cover(p));
    out
}

/// El archivo con sus etiquetas y, en MP3, la letra sincronizada de ID3 (SYLT), que lofty entrega sin interpretar.
fn open(p: &Path) -> Option<(TaggedFile, Option<Lyrics>)> {
    let opt = ParseOptions::new().read_properties(false).parsing_mode(ParsingMode::Relaxed);
    let probe = Probe::open(p).ok()?.options(opt).guess_file_type().ok()?;
    if probe.file_type() != Some(FileType::Mpeg) {
        return Some((probe.read().ok()?, None));
    }
    let mut r = probe.into_inner();
    r.rewind().ok()?;
    let f = MpegFile::read_from(&mut r, opt).ok()?;
    let sylt = f.id3v2().and_then(|t| {
        t.into_iter().find_map(|fr| match fr {
            Frame::Binary(b) if fr.id_str() == "SYLT" => parse_sylt(&b.data),
            _ => None,
        })
    });
    Some((f.into(), sylt))
}

fn sidecar(p: &Path) -> Option<Lyrics> {
    let mut b = Vec::new();
    std::fs::File::open(p.with_extension("lrc")).ok()?.take(512 * 1024).read_to_end(&mut b).ok()?;
    parse(&decode_text(&b))
}

/// UTF-8 o UTF-16 con BOM; si no es UTF-8 válido, Windows-1252.
fn decode_text(b: &[u8]) -> String {
    match b {
        [0xFF, 0xFE, r @ ..] => utf16(r, false),
        [0xFE, 0xFF, r @ ..] => utf16(r, true),
        _ => {
            let b = b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b);
            std::str::from_utf8(b).map_or_else(|_| b.iter().map(|&c| cp1252(c)).collect(), Into::into)
        }
    }
}

fn utf16(b: &[u8], big: bool) -> String {
    let u: Vec<u16> = b.chunks_exact(2).map(|c| if big { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) }).collect();
    String::from_utf16_lossy(&u)
}

fn cp1252(b: u8) -> char {
    const HIGH: &str = "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8d}Ž\u{8f}\u{90}‘’“”•–—˜™š›œ\u{9d}žŸ";
    match b {
        0x80..=0x9F => HIGH.chars().nth(b as usize - 0x80).unwrap(),
        _ => b as char,
    }
}

// ------------------------------------------------------------ LRC

/// Marca `[1:02.34]` (o `<…>` en las palabras) al principio de `s`: milisegundos y lo que sigue.
fn stamp(s: &str, open: char, close: char) -> Option<(u64, &str)> {
    let (inner, rest) = s.strip_prefix(open)?.split_once(close)?;
    let (min, sec) = inner.split_once(':')?;
    let (sec, frac) = sec.split_once(['.', ':']).unwrap_or((sec, "0"));
    let num = |s: &str, max: usize| {
        ((1..=max).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse::<u64>().ok()).flatten()
    };
    let ms = num(frac, 3)? * [100, 10, 1][frac.len() - 1];
    Some((num(min, 3)? * 60_000 + num(sec, 2)? * 1000 + ms, rest))
}

/// Quita las marcas de cada palabra (LRC ampliado).
fn strip_word_times(s: &str) -> String {
    let (mut out, mut s) = (String::new(), s);
    while let Some(i) = s.find('<') {
        out.push_str(&s[..i]);
        s = match stamp(&s[i..], '<', '>') {
            Some((_, rest)) => rest,
            None => {
                out.push('<');
                &s[i + 1..]
            }
        };
    }
    out + s
}

/// `[ar:Artista]` y demás datos del archivo: nombre y valor.
fn header(s: &str) -> Option<(&str, &str)> {
    let (k, v) = s.strip_prefix('[')?.strip_suffix(']')?.split_once(':')?;
    (!k.is_empty() && k.bytes().all(|b| b.is_ascii_alphabetic() || b == b'#')).then_some((k, v.trim()))
}

pub fn parse(text: &str) -> Option<Lyrics> {
    let (mut timed, mut plain, mut offset) = (Vec::new(), Vec::new(), 0i64);
    for line in text.replace("\r\n", "\n").split(['\n', '\r']) {
        let line = line.trim_matches(|c: char| c.is_whitespace() || c == '\0');
        if let Some((k, v)) = header(line) {
            if k.eq_ignore_ascii_case("offset") {
                offset = v.parse().unwrap_or(0);
            }
            continue;
        }
        let (mut times, mut rest) = (Vec::new(), line);
        while let Some((ms, r)) = stamp(rest, '[', ']') {
            times.push(ms);
            rest = r.trim_start();
        }
        if times.is_empty() {
            plain.push((0, line.to_string()));
        } else {
            let t = strip_word_times(rest).trim().to_string();
            timed.extend(times.into_iter().map(|ms| (ms, t.clone())));
        }
    }
    if !timed.is_empty() {
        return Lyrics::timed(timed.into_iter().map(|(ms, t)| (ms.saturating_add_signed(offset.saturating_neg()), t)).collect());
    }
    let first = plain.iter().position(|l| !l.1.is_empty())?;
    let last = plain.iter().rposition(|l| !l.1.is_empty())?;
    Some(Lyrics { lines: plain.drain(first..=last).collect(), synced: false })
}

/// Cuerpo de SYLT: codificación, idioma (3), formato de tiempo, tipo, descripción y luego texto + milisegundos.
fn parse_sylt(b: &[u8]) -> Option<Lyrics> {
    let (&enc, &format) = (b.first()?, b.get(4)?);
    if format != 2 {
        return None; // 1 = en cuadros MPEG
    }
    let wide = enc == 1 || enc == 2;
    // Texto hasta su terminador, y dónde sigue
    let next = |p: usize| -> Option<(&[u8], usize)> {
        let b = b.get(p..)?;
        if wide {
            let n = b.chunks_exact(2).position(|c| c == [0, 0])? * 2;
            Some((&b[..n], p + n + 2))
        } else {
            let n = b.iter().position(|&c| c == 0)?;
            Some((&b[..n], p + n + 1))
        }
    };
    let (desc, mut p) = next(6)?;
    // A veces solo la descripción trae el orden de los bytes
    let big = enc == 2 || desc.starts_with(&[0xFE, 0xFF]);
    let mut out = Vec::new();
    while let Some((t, end)) = next(p) {
        let Some(ms) = b.get(end..end + 4) else { break };
        let t = match (enc, t) {
            (1, [0xFF, 0xFE, r @ ..]) => utf16(r, false),
            (1, [0xFE, 0xFF, r @ ..]) => utf16(r, true),
            (1 | 2, _) => utf16(t, big),
            (3, _) => String::from_utf8_lossy(t).into_owned(),
            _ => fix_mojibake(&t.iter().map(|&c| c as char).collect::<String>()),
        };
        out.push((u32::from_be_bytes(ms.try_into().unwrap()) as u64, t.replace('\r', "").replace('\n', " ").trim().to_string()));
        p = end + 4;
    }
    Lyrics::timed(out)
}

// ------------------------------------------------------------ carátula

fn folder_cover(p: &Path) -> Option<RgbaImage> {
    let dir = p.parent()?;
    ["cover", "folder", "front", "album", "albumart"].iter().find_map(|n| {
        ["jpg", "jpeg", "png"].iter().find_map(|e| {
            let f = std::fs::File::open(dir.join(format!("{n}.{e}"))).ok()?;
            let mut b = Vec::new();
            BufReader::new(f).take(32 << 20).read_to_end(&mut b).ok()?;
            decode(&b)
        })
    })
}

fn decode(data: &[u8]) -> Option<RgbaImage> {
    let mut r = image::ImageReader::new(Cursor::new(data)).with_guessed_format().ok()?;
    let mut lim = image::Limits::default();
    lim.max_image_width = Some(12_000);
    lim.max_image_height = Some(12_000);
    r.limits(lim);
    let i = r.decode().ok()?;
    Some(if i.width().max(i.height()) > COVER { i.thumbnail(COVER, COVER) } else { i }.to_rgba8())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(l: &Lyrics) -> Vec<(u64, &str)> {
        l.lines.iter().map(|x| (x.0, x.1.as_str())).collect()
    }

    #[test]
    fn lrc() {
        let l = parse("[ar:Alguien]\r\n[offset:+500]\r\n[00:12.50][01:02.5]Coro\r\n[00:05]<00:05.10>Pri<00:06.00>mera <3\r\n[00:20.123]\r\nsuelta").unwrap();
        assert!(l.synced);
        assert_eq!(lines(&l), [(4500, "Primera <3"), (12000, "Coro"), (19623, ""), (62000, "Coro")]);
        assert_eq!([0, 4500, 12000, 99_999].map(|t| l.at(t)), [None, Some(0), Some(1), Some(3)]);
    }

    #[test]
    fn plain_text() {
        let l = parse("\n\n[Coro]\nHola\n\nAdiós\n\n").unwrap();
        assert_eq!((lines(&l), l.at(5000)), (vec![(0, "[Coro]"), (0, "Hola"), (0, ""), (0, "Adiós")], None));
        assert_eq!((parse(" \n "), parse("[ti:Solo datos]")), (None, None));
        // Marcas mal formadas, o cortes en medio de una letra con tilde
        for s in ["[", "[:]", "[1:2:3:4]é", "[00:0é]", "<", "[é:ñ]", "[9999:00]x"] {
            assert!(parse(s).is_none_or(|l| !l.synced), "{s}");
        }
    }

    #[test]
    fn encodings() {
        assert_eq!(decode_text(b"\xEF\xBB\xBFa\xC3\xB1o"), "año");
        assert_eq!(decode_text(b"a\xF1o \x96 \x80"), "año – €");
        assert_eq!(decode_text(b"\xFF\xFEa\0\xF1\0"), "añ");
        assert_eq!(decode_text(b"\xFE\xFF\0a\0\xF1"), "añ");
    }

    #[test]
    fn sylt() {
        let mut b = b"\x03spa\x02\x01desc\0".to_vec();
        b.extend(b"Dos\0\0\0\x07\xD0Uno \xC3\xB1\0\0\0\x03\xE8");
        assert_eq!(lines(&parse_sylt(&b).unwrap()), [(1000, "Uno ñ"), (2000, "Dos")]);
        // UTF-16 con el orden de bytes solo en la descripción
        let mut b = b"\x01spa\x02\x01\xFE\xFF\0\0\0a\0\xF1\0\0\0\0\0\x05".to_vec();
        assert_eq!(lines(&parse_sylt(&b).unwrap()), [(5, "añ")]);
        for n in 0..b.len() {
            parse_sylt(&b[..n]);
        }
        b[4] = 1;
        assert!(parse_sylt(&b).is_none());
    }

    #[test]
    fn sidecar_and_folder_cover() {
        let d = std::env::temp_dir().join(format!("duramp-letra-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("Tema 1.5.LRC"), "[00:01.00]Hola").unwrap();
        RgbaImage::from_pixel(1600, 400, image::Rgba([200, 10, 10, 255])).save(d.join("Folder.png")).unwrap();
        std::fs::write(d.join("tema 1.5.mp3"), "no es audio").unwrap();
        let f = load(&d.join("tema 1.5.mp3"));
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(lines(&f.lyrics.unwrap()), [(1000, "Hola")]);
        assert_eq!(f.cover.unwrap().dimensions(), (800, 200));
    }
}
