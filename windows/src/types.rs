/// Extensiones que se pueden integrar en Windows. El orden es el de sus iconos en el .exe (`build.rs` también lee esta lista).
pub const TYPES: [&str; 10] = ["mp3", "flac", "wav", "m4a", "aac", "ogg", "oga", "opus", "mp4", "wsz"];
/// Número del primero; el 1 es el de la app
pub const FIRST_ICON: usize = 2;
