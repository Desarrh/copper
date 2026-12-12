<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/img/copper-wordmark.png">
    <img src="docs/img/copper-wordmark-light.png" width="360" alt="Copper">
  </picture>
</p>

<p align="center"><a href="https://github.com/Desarrh/copper/releases/latest/download/Copper-setup.exe"><b>⬇ Download Copper-setup.exe</b></a> · Windows 10/11 x64 · 4 MB</p>

Copper is a set of small Windows apps that replace tools I use every day: the file explorer, the task manager, the clipboard, a launcher, a to-do list, a media viewer, a YouTube client and a game library. They are native Rust programs (egui, drawn on the CPU), each one a single portable `.exe` of 8 to 19 MB. They start in well under a second, sit at about 0 % CPU when idle, need no admin rights and keep everything on your PC.

Each app works on its own. When two of them are installed they talk to each other (Launcher searches the file index of Files, Recap reads Clip's stats, and so on), but nothing depends on anything else.

The interface of every app is in French and English.

## The apps

| | App | What it does | Size | Download |
|---|---|---|---|---|
| <img src="docs/img/icon-centre.png" width="32"> | [**Control**](docs/centre.md) | All the PC settings in one tray panel: screen dimming and tint, per-app volume, mic, LEDs, game HUD | 11.2 MB | [Centre.exe](https://github.com/Desarrh/centre/releases/latest/download/Centre.exe) |
| <img src="docs/img/icon-explorateur.png" width="32"> | [**Files**](docs/explorateur.md) | Fast file explorer; files that change on disk show up live | 19.0 MB | [Explorateur.exe](https://github.com/Desarrh/explorateur/releases/latest/download/Explorateur.exe) |
| <img src="docs/img/icon-lanceur.png" width="32"> | [**Launcher**](docs/lanceur.md) | Keyboard launcher: Alt+Space, two letters, Enter. Apps, games, files, maths, conversions | 9.1 MB | [Lanceur.exe](https://github.com/Desarrh/lanceur/releases/latest/download/Lanceur.exe) |
| <img src="docs/img/icon-memoire.png" width="32"> | [**Clip**](docs/memoire.md) | Clipboard history kept for months, screenshots with annotations, local OCR | 10.7 MB | [Memoire.exe](https://github.com/Desarrh/memoire/releases/latest/download/Memoire.exe) |
| <img src="docs/img/icon-bilan.png" width="32"> | [**Recap**](docs/bilan.md) | Weekly review: sport, gaming and dev time on one page, with plain findings | 8.3 MB | [Bilan.exe](https://github.com/Desarrh/bilan/releases/latest/download/Bilan.exe) |
| <img src="docs/img/icon-taches.png" width="32"> | [**Tasks**](docs/taches.md) | Local to-do list in the spirit of Microsoft To Do, natural-language input, pomodoro | 10.4 MB | [Taches.exe](https://github.com/Desarrh/taches/releases/latest/download/Taches.exe) |
| <img src="docs/img/icon-vigie.png" width="32"> | [**Lookout**](docs/vigie.md) | Light task manager with a hunter for "ghost" RAM that no process owns | 11.6 MB | [Vigie.exe](https://github.com/Desarrh/vigie/releases/latest/download/Vigie.exe) |
| <img src="docs/img/icon-lecteur.png" width="32"> | [**Viewer**](docs/lecteur.md) | Opens and converts images, audio, video, PDF, Word and text, with a small video editor | 17.2 MB | [lecteur-universel.exe](https://github.com/Desarrh/lecteur-universel/releases/latest/download/lecteur-universel.exe) |
| <img src="docs/img/icon-tube.png" width="32"> | [**Tube**](docs/tube.md) | Native YouTube client signed in to your own account, up to 4K, mini-player | 14.3 MB | [Tube.exe](https://github.com/Desarrh/tube/releases/latest/download/Tube.exe) |
| <img src="docs/img/icon-ultimate.png" width="32"> | [**Ultimate**](docs/ultimate.md) | One library for all your PC games: Steam, Epic, GOG and any `.exe` | 9.3 MB | [Ultimate-setup.exe](https://github.com/Desarrh/ultimate/releases/latest/download/Ultimate-setup.exe) · [portable](https://github.com/Desarrh/ultimate/releases/latest/download/Ultimate-portable.exe) |

Sizes are those of the latest releases. The exe files and repositories still carry the original French names (Centre, Explorateur, Lanceur, Mémoire, Bilan, Tâches, Vigie, Lecteur universel). Every app checks GitHub for a new version once a day and updates itself after asking.

## Install everything

[**Copper-setup.exe**](https://github.com/Desarrh/copper/releases/latest/download/Copper-setup.exe) installs the apps you tick, for your user only (no admin prompt), into `%LOCALAPPDATA%\Programs\Copper\`. It downloads each app's latest `.exe` from its GitHub release, checks it against the release's SHA-256, adds Start menu shortcuts (folder *Copper*) and, if you want, starts the tray apps with Windows. It shows up once in *Settings › Apps › Installed apps*, where you can uninstall everything; your settings and data in `%APPDATA%` are kept.

Run it again later to update: apps that already match the latest release are skipped.

<p align="center"><img src="docs/img/installer.png" width="560" alt="The installer"></p>

Command line, for scripts: `Copper-setup.exe --auto` installs or updates every app without a window; `Copper-setup.exe --uninstall --quiet` removes them.

You can also skip the installer: download any single `.exe` from the table and run it from wherever you like.

## Requirements

- Windows 10 or 11, 64-bit.
- **Tube** also needs [Python 3](https://www.python.org/downloads/windows/) and the free *VP9 Video Extensions* and *AV1 Video Extension* from the Microsoft Store. On first start it downloads `yt-dlp` and `deno` into its own folder.
- **Ultimate** uses WebView2, which ships with Windows 11 and current Windows 10.
- **Control**'s LED tab talks to [OpenRGB](https://openrgb.org) if it is running.

## Building

Each app lives in its own repository (links on each app's page). The installer is in this one:

```
cargo build --release
```

It produces `target\release\copper.exe` (published as `Copper-setup.exe`). The shared look, icons, translation and update code come from [socle](https://github.com/Desarrh/socle).

## License

GPL-3.0-or-later.
