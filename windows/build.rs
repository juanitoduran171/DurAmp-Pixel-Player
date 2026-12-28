//! Genera los iconos del .exe a partir del logo del repositorio: el de la app y uno por cada tipo de archivo.

use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::imageops::{overlay, resize, FilterType::Lanczos3};
use image::{ExtendedColorType, Rgba, RgbaImage};
use std::path::Path;

include!("src/types.rs");

const SIZES: [u32; 9] = [16, 20, 24, 32, 40, 48, 64, 128, 256];
const DARK: Rgba<u8> = Rgba([34, 45, 50, 255]);
const YELLOW: Rgba<u8> = Rgba([230, 234, 48, 255]);
const WHITE: Rgba<u8> = Rgba([255, 255, 255, 255]);

fn main() {
    println!("cargo:rerun-if-changed=../images/icon.png");
    println!("cargo:rerun-if-changed=src/types.rs");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = std::env::var("OUT_DIR").unwrap();
    let out = Path::new(&out);
    let logo = image::open("../images/icon.png").expect("images/icon.png").to_rgba8();
    let mut r = winresource::WindowsResource::new();

    let app = out.join("duramp.ico");
    save(&app, |s| resize(&logo, s, s, Lanczos3));
    r.set_icon(app.to_str().unwrap());
    let mark = trim(&logo);
    for (i, ext) in TYPES.iter().enumerate() {
        let ico = out.join(format!("{ext}.ico"));
        save(&ico, |s| file_icon(&mark, ext, s));
        r.set_icon_with_id(ico.to_str().unwrap(), &(FIRST_ICON + i).to_string());
    }
    r.set("ProductName", "DurAmp Pixel Player");
    r.set("FileDescription", "DurAmp Pixel Player");
    r.compile().expect("recursos");
}

fn save(path: &Path, draw: impl Fn(u32) -> RgbaImage) {
    let frames: Vec<_> = SIZES.iter().map(|&s| IcoFrame::as_png(&draw(s), s, s, ExtendedColorType::Rgba8).expect("icono")).collect();
    IcoEncoder::new(std::fs::File::create(path).expect("icono")).encode_images(&frames).expect("icono");
}

/// El triángulo del logo, sin el fondo blanco que lo rodea.
fn trim(logo: &RgbaImage) -> RgbaImage {
    // Fuera del triángulo solo queda el borde redondeado del logo, que no es blanco del todo
    let (w, h) = (logo.width() as f32, logo.height() as f32);
    let inside = |x: u32, y: u32| x as f32 > 0.3 * w && (y as f32 - h / 2.0).abs() < (0.945 * w - x as f32) * 0.625;
    let logo = RgbaImage::from_fn(logo.width(), logo.height(), |x, y| if inside(x, y) { *logo.get_pixel(x, y) } else { WHITE });
    let ink = |p: &Rgba<u8>| p.0[..3].iter().any(|&c| c < 200);
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, _) in logo.enumerate_pixels().filter(|(_, _, p)| ink(p)) {
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
    }
    image::imageops::crop_imm(&logo, x0, y0, x1 - x0 + 1, y1 - y0 + 1).to_image()
}

/// Una ficha blanca con el logo y, debajo, una franja oscura con la extensión.
fn file_icon(mark: &RgbaImage, ext: &str, s: u32) -> RgbaImage {
    let px = if s < 128 { s / 16 } else { s / 17 }; // tamaño de cada píxel de las letras
    let band = s - 7 * px;
    let mut im = RgbaImage::from_fn(s, s, |_, y| if y < band { WHITE } else { DARK });

    let pad = px.max(s / 24);
    let h = band - 2 * pad;
    let w = (h * mark.width()).div_ceil(mark.height());
    overlay(&mut im, &resize(mark, w, h, Lanczos3), ((s - w) / 2) as i64, pad as i64);

    let text: Vec<_> = ext.to_uppercase().chars().map(glyph).collect();
    let width = text.iter().map(|g| g[0].len() as u32 + 1).sum::<u32>() - 1;
    let mut x = (s - width * px) / 2;
    for g in text {
        for (row, line) in g.iter().enumerate() {
            for (col, _) in line.bytes().enumerate().filter(|c| c.1 == b'#') {
                let (gx, gy) = (x + col as u32 * px, band + (1 + row as u32) * px);
                (0..px * px).for_each(|i| im.put_pixel(gx + i % px, gy + i / px, YELLOW));
            }
        }
        x += (g[0].len() as u32 + 1) * px;
    }
    // Esquinas redondeadas, un poco menos que las del logo
    let r = s as f32 / 9.0;
    for (x, y, p) in im.enumerate_pixels_mut() {
        let far = |v: u32| (r - (v as f32 + 0.5)).max(v as f32 + 0.5 - (s as f32 - r)).max(0.0);
        p[3] = ((r - far(x).hypot(far(y)) + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
    }
    im
}

/// Letras de 5 píxeles de alto: "FLAC" y "OPUS" caben justas en un icono de 16.
fn glyph(c: char) -> [&'static str; 5] {
    match c {
        'A' => [".#.", "#.#", "###", "#.#", "#.#"],
        'C' => [".##", "#..", "#..", "#..", ".##"],
        'F' => ["###", "#..", "##.", "#..", "#.."],
        'G' => [".##", "#..", "#.#", "#.#", ".##"],
        'L' => ["#..", "#..", "#..", "#..", "###"],
        'M' => ["#...#", "##.##", "#.#.#", "#...#", "#...#"],
        'O' => ["###", "#.#", "#.#", "#.#", "###"],
        'P' => ["##.", "#.#", "##.", "#..", "#.."],
        'S' => [".##", "#..", ".#.", "..#", "##."],
        'U' => ["#.#", "#.#", "#.#", "#.#", "###"],
        'V' => ["#.#", "#.#", "#.#", "#.#", ".#."],
        'W' => ["#...#", "#...#", "#.#.#", "##.##", "#...#"],
        'Z' => ["###", "..#", ".#.", "#..", "###"],
        '3' => ["##.", "..#", ".#.", "..#", "##."],
        '4' => ["#.#", "#.#", "###", "..#", "..#"],
        _ => panic!("falta dibujar la letra {c}"),
    }
}
