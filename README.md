<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/img/copper-wordmark.png">
    <img src="docs/img/copper-wordmark-light.png" width="360" alt="Copper">
  </picture>
</p>

<p align="center"><a href="https://github.com/Desarrh/copper/releases/latest/download/Copper-setup.exe"><b>⬇ Download Copper-setup.exe</b></a> · Windows 10/11 x64 · 4 MB</p>

Small native Windows apps in Rust. One portable `.exe` each, no admin rights, ~0 % CPU when idle, data stays local. French and English UI.

## The apps

| | App | What it does | Size | Download |
|---|---|---|---|---|
| <img src="docs/img/icon-centre.png" width="32"> | [**Control**](docs/centre.md) | PC settings in one tray panel: screen, sound, mic, LEDs, HUD | 11.2 MB | [Centre.exe](https://github.com/Desarrh/centre/releases/latest/download/Centre.exe) |
| <img src="docs/img/icon-explorateur.png" width="32"> | [**Files**](docs/explorateur.md) | File explorer with live updates | 19.0 MB | [Explorateur.exe](https://github.com/Desarrh/explorateur/releases/latest/download/Explorateur.exe) |
| <img src="docs/img/icon-lanceur.png" width="32"> | [**Launcher**](docs/lanceur.md) | Alt+Space launcher: apps, files, maths | 9.1 MB | [Lanceur.exe](https://github.com/Desarrh/lanceur/releases/latest/download/Lanceur.exe) |
| <img src="docs/img/icon-memoire.png" width="32"> | [**Clip**](docs/memoire.md) | Clipboard history, screenshots, OCR | 10.7 MB | [Memoire.exe](https://github.com/Desarrh/memoire/releases/latest/download/Memoire.exe) |
| <img src="docs/img/icon-bilan.png" width="32"> | [**Recap**](docs/bilan.md) | Your week on one page: sport, gaming, dev | 8.3 MB | [Bilan.exe](https://github.com/Desarrh/bilan/releases/latest/download/Bilan.exe) |
| <img src="docs/img/icon-taches.png" width="32"> | [**Tasks**](docs/taches.md) | To-do list with natural input and pomodoro | 10.4 MB | [Taches.exe](https://github.com/Desarrh/taches/releases/latest/download/Taches.exe) |
| <img src="docs/img/icon-vigie.png" width="32"> | [**Lookout**](docs/vigie.md) | Task manager that hunts wasted RAM | 11.6 MB | [Vigie.exe](https://github.com/Desarrh/vigie/releases/latest/download/Vigie.exe) |
| <img src="docs/img/icon-lecteur.png" width="32"> | [**Viewer**](docs/lecteur.md) | Opens and converts images, audio, video, PDF, Word, text | 17.2 MB | [lecteur-universel.exe](https://github.com/Desarrh/lecteur-universel/releases/latest/download/lecteur-universel.exe) |
| <img src="docs/img/icon-ultimate.png" width="32"> | [**Ultimate**](docs/ultimate.md) | One library for all your PC games | 9.3 MB | [Ultimate-setup.exe](https://github.com/Desarrh/ultimate/releases/latest/download/Ultimate-setup.exe) · [portable](https://github.com/Desarrh/ultimate/releases/latest/download/Ultimate-portable.exe) |

Exe and repo names are still the original French ones. Each app updates itself.

## Install everything

[**Copper-setup.exe**](https://github.com/Desarrh/copper/releases/latest/download/Copper-setup.exe) installs the apps you tick into `%LOCALAPPDATA%\Programs\Copper\` (no admin), checks each download's SHA-256, adds Start menu shortcuts and, optionally, Windows startup for tray apps. Run it again to update. Uninstall from *Settings › Apps*; app settings are kept.

<p align="center"><img src="docs/img/installer.png" width="520" alt="Installer"></p>

Scripts: `Copper-setup.exe --auto` installs or updates everything; `--uninstall --quiet` removes it.

## Requirements

- Windows 10 or 11, 64-bit.
- Ultimate needs WebView2 (built into current Windows).
- Control's LED tab needs [OpenRGB](https://openrgb.org) running.

## Building

`cargo build --release` builds the installer (`target\release\copper.exe`). Each app has its own repo; shared code is in [socle](https://github.com/Desarrh/socle).

## License

GPL-3.0-or-later.
