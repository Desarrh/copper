# <img src="img/icon-vigie.png" width="64"> Lookout

A lightweight Windows task manager with a built-in hunter for forgotten processes that hold RAM. The exe and the repository are still called Vigie (`Vigie.exe`).

**[Download Vigie.exe](https://github.com/Desarrh/vigie/releases/latest/download/Vigie.exe)** | [Repository](https://github.com/Desarrh/vigie)

## Features

- Process tree or flat list, sortable columns (status, CPU, memory, disk, GPU, ports, threads, PID), details pane with per-process graphs.
- End, end tree, suspend, set priority, switch to window, open location; trim a process's RAM without closing it.
- RAM hunter: forgotten dev servers, orphans of closed terminals, build daemons, windowless background apps, idle WSL and Docker. Safe targets are pre-checked; nothing is ended without confirmation.
- Kill by port: type `:3000` in the command palette.
- Project nap: suspends and wakes every process of a project folder in one click.
- Game mode: ends safe ghosts, puts background apps to sleep, clears standby memory (admin), switches the power plan; shows whether the last game's RAM peak fits.
- Startup apps with their current RAM and an on/off switch.
- Performance history: CPU, memory, GPU, disk, network.
- Can replace Task Manager for Ctrl+Shift+Esc. English and French.

## Processes

![Processes](img/vigie-procs.png)

## RAM hunter

![RAM hunter](img/vigie-hunter.png)

## Performance

![Performance](img/vigie-perf.png)

## Startup

![Startup](img/vigie-startup.png)

## Game mode

![Game mode confirmation](img/vigie-game.png)

## Command palette

![Command palette](img/vigie-palette.png)

## Appearance

![Appearance](img/vigie-appearance.png)

## Keyboard shortcuts

| Key | Action |
| --- | --- |
| Ctrl+K (or Ctrl+P) | Command palette |
| Ctrl+F or just type | Search by name, PID, title, command line, `:port` |
| Ctrl+1 / 2 / 3 / 4 | Processes / Hunter / Performance / Startup |
| ↑ ↓ PgUp PgDn Home End | Move (Shift extends the selection) |
| ← → | Collapse / expand (tree) |
| Enter | Switch to the process window |
| Del / Shift+Del | End / end tree |
| Space | Suspend / resume |
| Ctrl+E | Open file location |
| Ctrl+C / Ctrl+Shift+C | Copy name and PID / path |
| Ctrl+A | Select all |
| Ctrl+T | Tree / flat list |
| Ctrl+G | Game mode |
| F5 | Refresh now |
| Esc | Clear search / selection |

Ctrl+T, Ctrl+G and F5 can be changed in the menu (Shortcuts).

## Requirements

Windows 10 or 11. Clearing standby memory, Task Manager replacement and all-users startup entries ask for admin.

Back to [Copper](../README.md)
