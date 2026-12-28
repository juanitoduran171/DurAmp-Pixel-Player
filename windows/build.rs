//! Genera el icono del .exe a partir del logo del repositorio.
fn main() {
    println!("cargo:rerun-if-changed=../images/icon.png");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let ico = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("duramp.ico");
    let img = image::open("../images/icon.png").expect("images/icon.png");
    img.resize(256, 256, image::imageops::FilterType::Lanczos3).save(&ico).expect("icono");
    let mut r = winresource::WindowsResource::new();
    r.set_icon(ico.to_str().unwrap());
    r.set("ProductName", "DurAmp Pixel Player");
    r.set("FileDescription", "DurAmp Pixel Player");
    r.compile().expect("recursos");
}
