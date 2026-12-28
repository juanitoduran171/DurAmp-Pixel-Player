//! DurAmp Pixel Player para Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod analyzer;
mod app;
mod audio;
mod browse;
mod eq;
mod library;
mod lyrics;
mod media;
mod panel;
mod phases;
mod queue;
mod skin;
mod store;
mod tags;
mod text;
mod view;
mod vis;
mod win;

/// Español si Windows está en español; si no, inglés.
pub fn tr(es: &'static str, en: &'static str) -> &'static str {
    if win::spanish() { es } else { en }
}

fn main() {
    let ev = winit::event_loop::EventLoop::with_user_event().build().expect("ventana");
    let mut app = app::App::new(ev.create_proxy(), std::env::args_os().skip(1).map(Into::into).collect());
    ev.run_app(&mut app).expect("ventana");
}
