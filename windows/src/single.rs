//! Una sola ventana: si DurAmp ya está abierto, el segundo le pasa sus archivos y se cierra.
//!
//! El primero crea una tubería con nombre y se queda escuchando. El nombre depende de la carpeta de datos, para que la versión
//! instalada y una portable puedan estar abiertas a la vez sin mezclarse.

use std::fs::File;
use std::io::{Read, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::FromRawHandle;
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows_sys::Win32::Foundation::{GetLastError, ERROR_NO_DATA, ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND};
use windows_sys::Win32::System::Pipes::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};

/// Más que esto no es una lista de archivos de DurAmp
const MAX: u64 = 16 << 20;

pub struct Listener {
    name: String,
    pipe: HANDLE,
}

// El HANDLE solo lo usa el hilo que escucha
unsafe impl Send for Listener {}

pub enum Start {
    /// Es el primero (o no se pudo saber): abre la ventana
    First(Option<Listener>),
    /// Los archivos ya los tiene el otro
    Sent,
}

pub fn start(data: &Path, files: &[PathBuf]) -> Start {
    let name = pipe_name(data);
    // Si el otro se está cerrando justo ahora, a la siguiente vuelta este es el primero
    for _ in 0..100 {
        let pipe = create(&name, true);
        if pipe != INVALID_HANDLE_VALUE {
            return Start::First(Some(Listener { name, pipe }));
        }
        match File::options().write(true).open(&name) {
            Ok(mut f) => {
                // Permite que la ventana que ya está abierta pase al frente
                unsafe { AllowSetForegroundWindow(ASFW_ANY) };
                if f.write_all(&encode(files)).is_ok() {
                    return Start::Sent;
                }
            }
            // Está abierto como administrador: no se le puede hablar
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => break,
            // Atendiendo a otro, o cerrándose
            Err(_) => {}
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Start::First(None)
}

impl Listener {
    /// `got` recibe lo que manda cada DurAmp que se abra después; vacío si se abrió sin archivos.
    pub fn listen(self, got: impl Fn(Vec<PathBuf>) + Send + 'static) {
        std::thread::spawn(move || {
            let whole = self; // entero: suelto, el HANDLE no puede pasar a otro hilo
            let Listener { name, mut pipe } = whole;
            loop {
                // Si el otro ya se conectó, o hasta escribió y se fue, esto da error, pero sus datos están en la tubería
                let ok = unsafe { ConnectNamedPipe(pipe, std::ptr::null_mut()) } != 0
                    || matches!(unsafe { GetLastError() }, ERROR_PIPE_CONNECTED | ERROR_NO_DATA);
                // La siguiente se crea antes de cerrar esta, para que el nombre nunca quede libre
                let next = create(&name, false);
                let client = unsafe { File::from_raw_handle(pipe as _) };
                let mut data = Vec::new();
                if ok && client.take(MAX).read_to_end(&mut data).is_ok() {
                    got(decode(&data));
                }
                if next == INVALID_HANDLE_VALUE {
                    return;
                }
                pipe = next;
            }
        });
    }
}

fn create(name: &str, first: bool) -> HANDLE {
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let mode = PIPE_ACCESS_INBOUND | if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { 0 };
    let kind = PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
    unsafe { CreateNamedPipeW(name.as_ptr(), mode, kind, PIPE_UNLIMITED_INSTANCES, 0, 1 << 16, 0, std::ptr::null()) }
}

fn pipe_name(data: &Path) -> String {
    let full = std::path::absolute(data).unwrap_or_else(|_| data.into());
    // FNV-1a: igual en todas las versiones de DurAmp
    let hash = full.to_string_lossy().to_lowercase().bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    format!(r"\\.\pipe\DurAmp-{hash:016x}")
}

fn encode(files: &[PathBuf]) -> Vec<u8> {
    files.iter().flat_map(|p| p.as_os_str().encode_wide().chain([0])).flat_map(u16::to_le_bytes).collect()
}

fn decode(data: &[u8]) -> Vec<PathBuf> {
    let wide: Vec<u16> = data.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
    wide.split(|c| *c == 0).filter(|p| !p.is_empty()).map(|p| std::ffi::OsString::from_wide(p).into()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_one_hands_over_its_files() {
        let data = std::env::temp_dir().join(format!("duramp-single-{}", std::process::id()));
        let Start::First(Some(l)) = start(&data, &[]) else { panic!("no fue el primero") };
        let (tx, rx) = std::sync::mpsc::channel();
        l.listen(move |v| tx.send(v).unwrap());
        // Como al abrir muchas canciones elegidas en el explorador: un proceso por cada una, todos a la vez
        let all: Vec<_> = (0..40).map(|i| PathBuf::from(format!(r"C:\Música\ñandú 音楽 {i}.mp3"))).collect();
        std::thread::scope(|s| {
            for p in &all {
                s.spawn(|| assert!(matches!(start(&data, std::slice::from_ref(p)), Start::Sent)));
            }
        });
        let mut got: Vec<_> = (0..40).flat_map(|_| rx.recv_timeout(Duration::from_secs(5)).unwrap()).collect();
        got.sort();
        let mut want = all;
        want.sort();
        assert_eq!(got, want);
        assert!(matches!(start(&data, &[]), Start::Sent));
        assert!(rx.recv_timeout(Duration::from_secs(5)).unwrap().is_empty());
        // Otra carpeta de datos es otro DurAmp
        assert!(matches!(start(&data.join("otra"), &[]), Start::First(Some(_))));
    }
}
