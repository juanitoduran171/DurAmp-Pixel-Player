# DurAmp para Windows

Versión de escritorio de DurAmp Pixel Player, escrita en Rust. Usa los mismos skins que la app de Android.

## Compilar

Hace falta [Rust](https://rustup.rs) y Visual Studio Build Tools con "Desarrollo para el escritorio con C++".
CMake viene con Build Tools, pero tiene que estar en el `PATH` (lo usa la librería de Opus): lo más fácil es abrir
"Developer PowerShell for VS 2022".

```powershell
cd windows
cargo run --release
```

El programa queda en `target\release\duramp.exe`. Si la ruta del repositorio es muy larga, conviene poner
`CARGO_TARGET_DIR` en una carpeta corta.

Pruebas: `cargo test`. Con música propia: `$env:DURAMP_MUSIC="C:\Musica"; cargo test real_files -- --ignored --nocapture`

### Versión instalable y portable

Con [Inno Setup 6](https://jrsoftware.org/isinfo.php) instalado:

```powershell
powershell -ExecutionPolicy Bypass -File installer\build.ps1
```

Deja en `target\dist`:

- `DurAmp-x.y.z-setup.exe`: instala solo para el usuario, sin pedir administrador, y deja elegir qué extensiones integrar.
- `DurAmp-x.y.z-portable.zip`: se descomprime y se usa. Con `portable.txt` junto al programa, todo se guarda en su carpeta `data`.
  Si la música va en el mismo USB, la encuentra aunque cambie la letra del disco.

### Tipos de archivo

En el menú de la app, "Tipos de archivo" integra cada extensión en Windows (también en la portable): su icono, "Abrir con" y la
página de aplicaciones predeterminadas. Windows muestra el icono de DurAmp en las extensiones donde DurAmp es el
predeterminado, y eso solo lo puede elegir la persona. Los iconos los dibuja `build.rs` con el logo; la lista está en
`src/types.rs`.

## Teclas

| Tecla | Acción |
|---|---|
| `Z` `X` `C` `V` `B` | Anterior, reproducir, pausa, detener, siguiente |
| `Espacio` | Reproducir / pausa |
| `←` `→` | Retroceder / avanzar 5 s |
| `Ctrl`+`↑` `↓`, rueda sobre la ventana principal | Volumen |
| `S` / `R` | Aleatorio / repetir |
| `A` | Repetición A-B: marca el inicio, luego el final y por último la quita |
| `L` / `Mayús`+`L` | Abrir archivos / carpeta |
| `Entre`, `Supr`, `Ctrl`+`A` | Reproducir, quitar, seleccionar todo |
| `K` | Mostrar u ocultar la carátula y la letra |
| `N` | Abrir o cerrar el analizador |
| `Ctrl`+`F` | Buscar en la biblioteca |
| `Retroceso`, `Esc` | Salir del artista, álbum o carpeta abierto |

También funcionan las teclas multimedia, los botones de los audífonos y el panel de reproducción de Windows.

Doble clic en el balance o en una banda del EQ la devuelve al centro. La esquina inferior derecha cambia el alto de la lista.

## Letras y carátula

La letra se toma de un `.lrc` con el mismo nombre que la canción o, si no hay, de sus etiquetas. Si trae tiempos, la línea
que suena se resalta; un clic en una línea salta a ella y la rueda desplaza la letra. La carátula sale del archivo o de
`cover`, `folder`, `front`, `album` o `albumart` (`.jpg` o `.png`) en su carpeta. No se busca nada en internet.

El ecualizador ocupa el mismo lugar: el botón EQ cambia entre los dos.

## Analizador

Port de [Seven Phases Spectrum Analyzer](https://github.com/seven-phases/spectrum-analyzer) 1.09, Copyright (c) 2008-2015
Max Mikhailov, licencia MIT (el aviso completo está en `src/phases.rs`). Se abre manteniendo presionado el visualizador, como en
Android. Mide el sonido antes del ecualizador y del volumen. El puntero muestra la frecuencia y el nivel; doble clic reinicia
los picos y los promedios; clic derecho abre los presets, los ajustes y los colores.

## Código

| Archivo | Qué hace | En Android |
|---|---|---|
| `app.rs` | Ventana, ratón, teclado y menús | `MainActivity` |
| `view.rs` | Dibujo de las tres partes y sus zonas | `SkinView`, `EqView`, `PlaylistFrame` |
| `skin.rs` | Lectura de `.wsz` y lienzo de píxeles | `Skin` |
| `audio.rs` | Decodificación, remuestreo y salida | Media3 |
| `eq.rs` / `vis.rs` | Ecualizador / visualizador | `EqProcessor` / `Vis`, `VisTap` |
| `queue.rs` | Lista, aleatorio y repetición | Media3 |
| `library.rs` / `browse.rs` | Índice de música, favoritos e historial / contenido de cada pestaña | `Library` / `MainActivity` |
| `lyrics.rs` / `panel.rs` | Lectura de letra y carátula / su panel | `Lyrics` / `LyricsView` |
| `phases.rs` / `analyzer.rs` | Motor de Seven Phases / su panel | `SevenPhases`, `AnaTap` / `AnalyzerView` |
| `assoc.rs` / `types.rs` | Integración de extensiones en Windows / su lista | |
| `single.rs` | Una sola ventana: pasa los archivos al DurAmp ya abierto | |
| `taskbar.rs` | Vista previa de la barra de tareas: botones, y carátula o visualizador | |
| `media.rs` | Teclas multimedia y panel de Windows | Media3 |
| `tags.rs`, `text.rs`, `store.rs`, `win.rs` | Etiquetas, texto, ajustes y menús de Windows | |

La carpeta de música se revisa al arrancar y al volver a la ventana; solo se vuelven a leer los archivos nuevos o cambiados.

Los ajustes, la lista, el índice, los favoritos, los presets del analizador y los skins importados se guardan en `%APPDATA%\DurAmp` (en la portable, en su carpeta `data`;
para pruebas, en la de `DURAMP_DATA`).
