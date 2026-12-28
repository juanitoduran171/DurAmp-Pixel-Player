//! DurAmp Pixel Player para Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod analyzer;
mod app;
mod assoc;
mod audio;
mod browse;
mod eq;
mod library;
mod lyrics;
mod media;
mod panel;
mod phases;
mod queue;
mod single;
mod skin;
mod store;
mod tags;
mod taskbar;
mod text;
mod view;
mod vis;
mod win;

/// Español si Windows está en español; si no, inglés.
pub fn tr(es: &'static str, en: &'static str) -> &'static str {
    if win::spanish() { es } else { en }
}

fn main() {
    // Así integra las extensiones el instalador, y las quita el desinstalador
    if let Some(list) = std::env::args().nth(1).as_deref().and_then(|a| a.strip_prefix("--types=")) {
        return assoc::set_exactly(list);
    }
    // Rutas completas: el DurAmp que ya está abierto tiene otra carpeta actual
    let files: Vec<_> = std::env::args_os().skip(1).map(|a| std::path::absolute(&a).unwrap_or_else(|_| a.into())).collect();
    let single::Start::First(listener) = single::start(&store::dir(), &files) else { return };
    store::follow_drive();
    assoc::repair();
    if store::installed() {
        win::mark_running();
    }
    let ev = winit::event_loop::EventLoop::with_user_event().build().expect("ventana");
    if let Some(l) = listener {
        let proxy = ev.create_proxy();
        l.listen(move |files| drop(proxy.send_event(app::Msg::Open(files, std::time::Instant::now()))));
    }
    let mut app = app::App::new(ev.create_proxy(), files);
    ev.run_app(&mut app).expect("ventana");
}
