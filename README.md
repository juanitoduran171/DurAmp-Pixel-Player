<div align="center">

<img src="images/icon.png" width="120" alt="DurAmp icon">

# DurAmp Pixel Player

**The pixel-style music player for Android, now also for Windows.**<br>
Chunky buttons, a real 10-band EQ and classic `.wsz` skins, playing the music files you own.

**English** | [Español](README.es.md)

[![Download Windows](https://img.shields.io/badge/Download-Windows-0078D4?style=for-the-badge)](https://github.com/juanitoduran171/DurAmp-Pixel-Player/releases/tag/windows-v0.1.3) [![Download Android](https://img.shields.io/badge/Download-Android-2EA44F?style=for-the-badge&logo=android&logoColor=white)](https://github.com/juanitoduran171/DurAmp-Pixel-Player/releases/latest) [![Buy me a beer with PayPal](https://img.shields.io/badge/%F0%9F%8D%BA%20Buy%20me%20a%20beer-PayPal-0070BA?style=for-the-badge&logo=paypal&logoColor=white)](https://paypal.me/juanitoduranp)

<img src="images/main.png" width="30%" alt="Main window with cover, synced lyrics and track list"> <img src="images/eq.png" width="30%" alt="10-band equalizer"> <img src="images/analyzer.png" width="30%" alt="Hidden spectrum analyzer">

</div>

## Why DurAmp

- **Every pixel counts.** The whole player is drawn from a skin: buttons, digits, sliders, even the scrolling title.
- **Your music, your folder.** Pick a folder and it becomes your library. No account, no ads, and the app doesn't ask for internet access.
- **Made for big collections.** Built and used daily with a library of more than 4,000 tracks.

## Features

| | |
|---|---|
| **Skins** | Two built in, **DurAmp** and **DurAmp AMOLED** (pure black behind the lists and lyrics). Import any classic `.wsz` skin, or just open the file from another app |
| **Equalizer** | 10 bands with preamp, presets and a balance slider. Hold **EQ** for the system equalizer |
| **Lyrics** | Cover art next to synced lyrics, from an `.lrc` file or from the song's own tags |
| **Library** | Artists, genres, tracks, recent, favorites, added and folders, with fast search. It refreshes by itself when files change |
| **Android Auto** | Browse your library in the car, with favorite and shuffle buttons |
| **A/B repeat** | Loop any part of a song: one tap for the start, one for the end, one to clear |
| **Visualizer** | Spectrum or oscilloscope in the main window |
| **Hidden analyzer** | Hold the visualizer to open a port of the Seven Phases Spectrum Analyzer, handy when learning to mix and master |
| **Languages** | English and Spanish, following your device |

<div align="center">

<img src="images/amoled.png" width="30%" alt="DurAmp AMOLED skin"> <img src="images/artists.png" width="30%" alt="Artists tab"> <img src="images/presets.png" width="30%" alt="Equalizer presets">

</div>

## DurAmp for Windows

The same player, rewritten from scratch in **Rust** for Windows 10 and 11 (64-bit).

**Download:** [installer](https://github.com/juanitoduran171/DurAmp-Pixel-Player/releases/download/windows-v0.1.3/DurAmp-0.1.3-setup.exe) (4 MB) or [portable version](https://github.com/juanitoduran171/DurAmp-Pixel-Player/releases/download/windows-v0.1.3/DurAmp-0.1.3-portable.zip) (3 MB). See the [release notes](https://github.com/juanitoduran171/DurAmp-Pixel-Player/releases/tag/windows-v0.1.3).

<sub>The files are not digitally signed, so Windows may show "Windows protected your PC". To continue, choose "More info" and then "Run anyway".</sub>

<div align="center">

<img src="images/windows.png" width="42%" alt="DurAmp for Windows with cover, synced lyrics and playlist"> <img src="images/windows-analyzer.png" width="42%" alt="Spectrum analyzer in DurAmp for Windows">

</div>

### Light on your PC

| Playing music | DurAmp | Windows 11 Media Player |
|---|---|---|
| **CPU** | 0.5–1% | 14% |
| **Memory** | 78 MB | 300 MB |

<sub>Readings from Task Manager on the author's laptop. They are not a formal benchmark: numbers change with your PC, your library and what each app is doing at that moment.</sub>

- **Native code.** One program of about 7 MB, with no browser engine or extra runtime to install.
- **Draws only what changes.** If just the clock and the visualizer move, the rest of the window is left alone.
- **Streams the song.** It keeps about one second of decoded audio in memory, not the whole track.

### What it brings

- **Classic `.wsz` skins, 10-band EQ, synced lyrics, A/B repeat and the Seven Phases analyzer**, like on Android.
- **Library** with artists, genres, favorites, recent and search, tested with 4,200 songs.
- **Gapless playback** and support for media keys, the Windows media controls and a taskbar preview with buttons and the album cover or visualizer.
- **Installer or portable.** The installer doesn't need administrator rights. The portable version keeps everything in its own folder, and finds the music on your USB drive even if the drive letter changes.
- **An icon for each format.** Choose which file types to integrate.

<div align="center">

<img src="images/windows-icons.png" width="80%" alt="File icons for MP3, FLAC, WAV, M4A, AAC, OGG, OGA, OPUS, MP4 and WSZ">

</div>

The [source code and build steps](https://github.com/juanitoduran171/DurAmp-Pixel-Player/tree/windows-rust/windows) are in the `windows-rust` branch.

## Supported formats

| Type | Formats |
|---|---|
| **Audio** | MP3, FLAC, AAC (`.m4a`), Ogg Vorbis, Opus, WAV |
| **Lyrics** | `.lrc` files, and lyrics embedded in MP3, FLAC, Ogg, Opus and M4A |
| **Skins** | Classic `.wsz` |

The display shows bitrate and sample rate for each song, FLAC included.

## Install on Android

1. On your phone, download the `.apk` from the [latest release](https://github.com/juanitoduran171/DurAmp-Pixel-Player/releases/latest). You need Android 8.0 or later.
2. Open it and allow installing apps from that source.
3. Open DurAmp, allow access to your music and choose your music folder.

**Android Auto:** apps installed outside the Play Store stay hidden until you turn on **Unknown sources** in Android Auto's developer settings.

## Good to know

- **EJECT** or the top left corner opens the menu: folder, library, skins and more.
- Tap the time to switch between elapsed and remaining.
- Double tap the balance slider to center it.
- Hold a song to play it next, add it to favorites or see more from that artist.

## Support the project

DurAmp is free. Donations are optional and unlock nothing.

[![Buy me a beer with PayPal](https://img.shields.io/badge/%F0%9F%8D%BA%20Buy%20me%20a%20beer-PayPal-0070BA?style=for-the-badge&logo=paypal&logoColor=white)](https://paypal.me/juanitoduranp)

## Credits

- Made by **Juanito Durán**.
- Spectrum analyzer: port of [Seven Phases Spectrum Analyzer](https://github.com/seven-phases/spectrum-analyzer) 1.09, Copyright (c) 2008-2015 Max Mikhailov, MIT License.
- Playback: [AndroidX Media3](https://github.com/androidx/media).

## License

[MIT](LICENSE), Copyright (c) 2026 Juanito Durán. The spectrum analyzer keeps its own MIT notice, listed above.

**The logo is not covered by the MIT License.** The triangle logo is © Juanito Durán, all rights reserved, wherever it appears in this repository: app icon, skins and images. If you publish your own version, use a different logo.

"Pixel" is about the pixel art look. DurAmp is not affiliated with Google Pixel or Winamp. The songs, artists and covers in the screenshots are made up.
