<div align="center">

<img src="images/icon.png" width="120" alt="Icono de DurAmp">

# DurAmp Pixel Player

**El reproductor de música con estilo pixel para Android, y ahora también para Windows.**<br>
Botones de los de antes, ecualizador de 10 bandas y skins clásicos `.wsz`, con los archivos de música que ya tienes.

[English](README.md) | **Español**

[![Descargar Windows](https://img.shields.io/badge/Descargar-Windows-0078D4?style=for-the-badge)](https://github.com/juanitoduran171/DurAmp-Pixel-Player/releases/tag/windows-v0.1.3) [![Descargar Android](https://img.shields.io/badge/Descargar-Android-2EA44F?style=for-the-badge&logo=android&logoColor=white)](https://github.com/juanitoduran171/DurAmp-Pixel-Player/releases/latest) [![Cómprame una cerveza por PayPal](https://img.shields.io/badge/%F0%9F%8D%BA%20C%C3%B3mprame%20una%20cerveza-PayPal-0070BA?style=for-the-badge&logo=paypal&logoColor=white)](https://paypal.me/juanitoduranp)

<img src="images/main-es.png" width="30%" alt="Ventana principal con carátula, letra sincronizada y lista"> <img src="images/eq.png" width="30%" alt="Ecualizador de 10 bandas"> <img src="images/analyzer.png" width="30%" alt="Analizador de espectro oculto">

</div>

## Por qué DurAmp

- **Cada píxel cuenta.** Todo el reproductor se dibuja con el skin: botones, números, deslizadores y hasta el título que se desplaza.
- **Tu música, tu carpeta.** Eliges una carpeta y esa es tu biblioteca. Sin cuenta, sin anuncios, y la app no pide acceso a internet.
- **Hecho para colecciones grandes.** Se creó y se usa a diario con una biblioteca de más de 4000 pistas.

## Características

| | |
|---|---|
| **Skins** | Dos incluidos, **DurAmp** y **DurAmp AMOLED** (negro puro detrás de las listas y la letra). Importa cualquier skin clásico `.wsz`, o abre el archivo desde otra app |
| **Ecualizador** | 10 bandas con preamplificador, presets y balance. Mantén presionado **EQ** para abrir el del sistema |
| **Letras** | Carátula junto a la letra sincronizada, desde un archivo `.lrc` o las etiquetas de la canción |
| **Biblioteca** | Artistas, géneros, pistas, recientes, favoritos, añadidos y carpetas, con búsqueda rápida. Se actualiza sola cuando cambian los archivos |
| **Android Auto** | Recorre tu biblioteca en el auto, con botones de favorito y aleatorio |
| **Repetición A/B** | Repite un tramo de la canción: un toque marca el inicio, otro el final y otro lo borra |
| **Visualizador** | Espectro u osciloscopio en la ventana principal |
| **Analizador oculto** | Mantén presionado el visualizador para abrir un port del Seven Phases Spectrum Analyzer, útil para aprender mezcla y masterización |
| **Idiomas** | Español e inglés, según el dispositivo |

<div align="center">

<img src="images/amoled.png" width="30%" alt="Skin DurAmp AMOLED"> <img src="images/artists.png" width="30%" alt="Pestaña de artistas"> <img src="images/presets.png" width="30%" alt="Presets del ecualizador">

</div>

## DurAmp para Windows

El mismo reproductor, escrito desde cero en **Rust** para Windows 10 y 11 (64 bits).

**Descargar:** [instalador](https://github.com/juanitoduran171/DurAmp-Pixel-Player/releases/download/windows-v0.1.3/DurAmp-0.1.3-setup.exe) (4 MB) o [versión portable](https://github.com/juanitoduran171/DurAmp-Pixel-Player/releases/download/windows-v0.1.3/DurAmp-0.1.3-portable.zip) (3 MB). Mira las [notas de la versión](https://github.com/juanitoduran171/DurAmp-Pixel-Player/releases/tag/windows-v0.1.3).

<sub>Los archivos no tienen firma digital, así que Windows puede mostrar "Windows protegió su PC". Para continuar, elige "Más información" y luego "Ejecutar de todas formas".</sub>

<div align="center">

<img src="images/windows.png" width="42%" alt="DurAmp para Windows con carátula, letra sincronizada y lista"> <img src="images/windows-analyzer.png" width="42%" alt="Analizador de espectro en DurAmp para Windows">

</div>

### Ligero con tu PC

| Reproduciendo música | DurAmp | Reproductor multimedia de Windows 11 |
|---|---|---|
| **CPU** | 0,5–1 % | 14 % |
| **Memoria** | 78 MB | 300 MB |

<sub>Valores del Administrador de tareas en la laptop del autor. No es una prueba de rendimiento formal: cambian según el PC, la biblioteca y lo que haga cada app en ese momento.</sub>

- **Código nativo.** Un solo programa de unos 7 MB, sin motor de navegador ni componentes extra que instalar.
- **Dibuja solo lo que cambia.** Si solo se mueven el reloj y el visualizador, el resto de la ventana no se toca.
- **Lee la canción por partes.** Mantiene en memoria cerca de un segundo de audio decodificado, no la pista entera.

### Qué trae

- **Skins clásicos `.wsz`, ecualizador de 10 bandas, letra sincronizada, repetición A/B y el analizador Seven Phases**, como en Android.
- **Biblioteca** con artistas, géneros, favoritos, recientes y búsqueda, probada con 4200 canciones.
- **Reproducción sin cortes** entre canciones, teclas multimedia, controles de Windows y vista previa en la barra de tareas con botones y la carátula o el visualizador.
- **Instalable o portable.** El instalador no pide administrador. La portable guarda todo en su carpeta y encuentra la música de tu USB aunque cambie la letra del disco.
- **Un icono para cada formato.** Tú eliges qué extensiones integrar.

<div align="center">

<img src="images/windows-icons.png" width="80%" alt="Iconos de archivo para MP3, FLAC, WAV, M4A, AAC, OGG, OGA, OPUS, MP4 y WSZ">

</div>

El [código y los pasos para compilar](https://github.com/juanitoduran171/DurAmp-Pixel-Player/tree/windows-rust/windows) están en la rama `windows-rust`.

## Formatos admitidos

| Tipo | Formatos |
|---|---|
| **Audio** | MP3, FLAC, AAC (`.m4a`), Ogg Vorbis, Opus, WAV |
| **Letras** | Archivos `.lrc` y letras dentro de MP3, FLAC, Ogg, Opus y M4A |
| **Skins** | `.wsz` clásicos |

El visor muestra los kbps y kHz de cada canción, también en FLAC.

## Instalar en Android

1. En el teléfono, descarga el `.apk` de la [última versión](https://github.com/juanitoduran171/DurAmp-Pixel-Player/releases/latest). Necesitas Android 8.0 o posterior.
2. Ábrelo y permite instalar apps desde esa fuente.
3. Abre DurAmp, permite el acceso a tu música y elige la carpeta.

**Android Auto:** las apps instaladas fuera de Play Store no aparecen hasta activar **Fuentes desconocidas** en los ajustes de desarrollador de Android Auto.

## Conviene saber

- **EJECT** o la esquina superior izquierda abren el menú: carpeta, biblioteca, skins y más.
- Toca el tiempo para alternar entre transcurrido y restante.
- Un doble toque en el balance lo centra.
- Mantén presionada una canción para que suene a continuación, agregarla a favoritos o ver más de ese artista.

## Apoya el proyecto

DurAmp es gratis. Las donaciones son opcionales y no desbloquean nada.

[![Cómprame una cerveza por PayPal](https://img.shields.io/badge/%F0%9F%8D%BA%20C%C3%B3mprame%20una%20cerveza-PayPal-0070BA?style=for-the-badge&logo=paypal&logoColor=white)](https://paypal.me/juanitoduranp)

## Créditos

- Hecho por **Juanito Durán**.
- Analizador de espectro: port de [Seven Phases Spectrum Analyzer](https://github.com/seven-phases/spectrum-analyzer) 1.09, Copyright (c) 2008-2015 Max Mikhailov, licencia MIT.
- Reproducción: [AndroidX Media3](https://github.com/androidx/media).

## Licencia

[MIT](LICENSE), Copyright (c) 2026 Juanito Durán. El analizador de espectro conserva su propio aviso MIT, indicado arriba.

**El logo no está cubierto por la licencia MIT.** El logo de triángulos es © Juanito Durán, todos los derechos reservados, en cualquier parte del repositorio donde aparezca: icono de la app, skins e imágenes. Si publicas tu propia versión, usa otro logo.

"Pixel" se refiere al estilo de pixel art. DurAmp no tiene relación con Google Pixel ni con Winamp. Las canciones, artistas y carátulas de las capturas son inventados.
