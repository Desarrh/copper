# <img src="img/icon-memoire.png" width="64"> Clip

Clipboard history and screenshot tool for Windows: keeps what you copy for months, searches it (including text inside images) and drags any entry back into another app. Single portable exe, no admin rights, everything stays on your PC. (The exe and the repository are still called `Memoire.exe` / `memoire`.)

**[Download Memoire.exe](https://github.com/Desarrh/memoire/releases/latest/download/Memoire.exe)** | [Repository](https://github.com/Desarrh/memoire)

## Features

- History of text, images and files, with fuzzy search and local OCR.
- Screenshots with Ctrl+Shift+S: region, window or screen, with arrow, box and blur.
- Drag and drop entries; paste as JSON, case changes, paths, trimmed text.
- Secrets stay masked, are left out of search and are wiped from the clipboard after 30 s. Storage is encrypted.
- Themes, background image. English and French.
- Command line: `--chercher <query> --json`, `--copier <id>`, `--stats-semaine --json`.

## Screenshots

![Today](img/memoire-main.png)

![Item detail](img/memoire-detail.png)

![Search](img/memoire-search.png)

![Appearance settings](img/memoire-settings.png)

![Command palette](img/memoire-palette.png)

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| Alt+V | Open the history (fallback Ctrl+Shift+V) |
| Ctrl+Shift+S | Screenshot |
| Enter | Copy the selected item |
| Space | Open the item large |
| Alt+1 ... 9 | Copy one of the first nine items |
| Ctrl+K | Command palette |
| Ctrl+P | Pin / unpin |
| Ctrl+R | Reveal a hidden secret |
| Ctrl+Shift+C | Copy the text found in an image |
| Ctrl+E | Show in File Explorer |
| Ctrl+T | Keep on top |
| Del | Delete |
| F1 | Help |

## Requirements

Windows 10 or 11. OCR uses the recognition languages installed in Windows.

---

Back to [Copper](../README.md)
