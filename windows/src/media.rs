//! Teclas multimedia, botones de los audífonos y panel de reproducción de Windows.

use souvlaki::{MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig, SeekDirection};
use std::time::Duration;

pub enum Key {
    Play,
    Pause,
    Toggle,
    Stop,
    Next,
    Prev,
    SeekBy(i64),
    SeekTo(u64),
    Favorite,
}

pub struct Media {
    ctl: MediaControls,
}

impl Media {
    /// None si Windows no lo ofrece: el reproductor funciona igual sin esto.
    pub fn new(hwnd: isize, on_key: impl Fn(Key) + Send + 'static) -> Option<Media> {
        let cfg = PlatformConfig { dbus_name: "duramp", display_name: "DurAmp", hwnd: Some(hwnd as *mut _) };
        let mut ctl = MediaControls::new(cfg).ok()?;
        ctl.attach(move |e| {
            on_key(match e {
                MediaControlEvent::Play => Key::Play,
                MediaControlEvent::Pause => Key::Pause,
                MediaControlEvent::Toggle => Key::Toggle,
                MediaControlEvent::Stop => Key::Stop,
                MediaControlEvent::Next => Key::Next,
                MediaControlEvent::Previous => Key::Prev,
                MediaControlEvent::Seek(SeekDirection::Forward) => Key::SeekBy(5000),
                MediaControlEvent::Seek(SeekDirection::Backward) => Key::SeekBy(-5000),
                MediaControlEvent::SetPosition(p) => Key::SeekTo(p.0.as_millis() as u64),
                _ => return,
            })
        })
        .ok()?;
        Some(Media { ctl })
    }

    pub fn show(&mut self, title: &str, artist: &str, duration_ms: u64) {
        let duration = (duration_ms > 0).then(|| Duration::from_millis(duration_ms));
        let _ = self.ctl.set_metadata(MediaMetadata { title: Some(title), artist: Some(artist), duration, ..Default::default() });
    }

    /// `playing`: None = detenido.
    pub fn state(&mut self, playing: Option<bool>, at_ms: u64) {
        let progress = Some(MediaPosition(Duration::from_millis(at_ms)));
        let _ = self.ctl.set_playback(match playing {
            None => MediaPlayback::Stopped,
            Some(true) => MediaPlayback::Playing { progress },
            Some(false) => MediaPlayback::Paused { progress },
        });
    }
}
