# MapScreenSaver

A screen saver for Windows, written in Rust: an old map of a fantasy land that changes as the years pass. Villages are
founded, grow, empty and are settled again; roads and rivers move; woods creep back; kingdoms rise and fall. Now and then
time slows so that you can watch a ship set sail, an orc host march or a dragon take wing. The map is on the main monitor,
and the others go dark.

Some worlds see the Long Night: the sky darkens, snow and ice creep over the land and sea, and lamps burn in the towns
until the thaw. To see it without waiting, set the `MAP_LONG_NIGHT` environment variable before running the screen saver.

<p align="center">
  <a href="https://github.com/CodeGator/MapScreenSaver/actions/workflows/check.yml?query=branch%3Amain"><img alt="Check status" src="https://img.shields.io/github/actions/workflow/status/CodeGator/MapScreenSaver/check.yml?branch=main&style=flat-square&label=check&labelColor=16222c&logo=github&logoColor=white"></a>
  <a href="https://github.com/CodeGator/MapScreenSaver/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/CodeGator/MapScreenSaver?style=flat-square&label=release&labelColor=16222c&color=fad21e"></a>
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-fad21e?style=flat-square&labelColor=16222c"></a>
  <br>
  <img alt="Runs on Windows x64" src="https://img.shields.io/badge/runs%20on-Windows%20x64-fad21e?style=flat-square&labelColor=16222c">
  <img alt="Written in Rust" src="https://img.shields.io/badge/written%20in-Rust-fad21e?style=flat-square&labelColor=16222c&logo=rust&logoColor=white">
</p>

<p align="center">
  <a href="https://github.com/CodeGator/MapScreenSaver/releases/latest"><img alt="Download MapScreenSaver for Windows" height="40" src="https://img.shields.io/badge/Download%20for%20Windows-16222c?style=for-the-badge"></a>
</p>

![A map with an orc host on the march](docs/images/map.png)

## Install

Download the `.msi` from the
[latest release](https://github.com/CodeGator/MapScreenSaver/releases/latest) and run it,
then choose **MapScreenSaver** in Windows' screen saver settings. The
installer is not code-signed, so Windows may warn before running it.

## Build

```powershell
cargo build --release
Copy-Item target\release\MapScreenSaver.exe target\release\MapScreenSaver.scr
```

Copy `MapScreenSaver.scr` somewhere permanent, then right click it and choose
**Install**. Windows runs the file from where it is.

To build the installer (`.msi`), run `tools\build-installer.ps1`. It needs the WiX Toolset v5.
The installer is not code-signed, so Windows may warn before running it.

## Switches

| Switch | Does |
| --- | --- |
| `/s` | Run full screen on every monitor |
| `/p <handle>` | Draw in the preview box |
| `/c` or none | Show the settings |

## Where things are

| Path | Holds |
| --- | --- |
| `src/map/land.rs` | The coast, the hills and the rivers |
| `src/map/history.rs`, `events.rs`, `realms.rs` | What happens as time passes |
| `src/map/night.rs` | The Long Night |
| `src/map/paint.rs`, `text.rs` | Drawing and lettering |
| `src/scene.rs`, `src/blit.wgsl` | Putting the drawing on the screen |
| `src/gpu.rs` | The graphics device |
| `src/saver.rs` | Windows, timer and input |
| `src/solo.rs` | Keeps CodeGator screen savers from running on top of one another |
| `src/host.rs` | Whether the computer is on its battery |
| `src/settings.rs` | The Settings dialog |
| `src/options.rs` | Settings stored in the registry |
| `src/about.rs` | The About window |
| `src/picture.rs` | Saves pictures of a few maps: `cargo test --release -- --ignored` |
| `docs/prototype/map.html` | The browser sketch the screen saver grew from |
| `assets/` | The About icon |

The lettering uses Palatino Linotype, or Georgia, as installed with Windows. No font is included.

## Settings

| Setting | Does |
| --- | --- |
| Quality | Low, Medium or High. Choose a lower one if it stutters or the computer runs hot |
| Orcs and Dragons | Off, now and then or often |
| New Map Every | 5, 15 or 30 minutes, or 1 hour |
| Pace | From 1, leisurely, to 5, brisk |
| Go Dark After | 15 minutes, 30 minutes, 1 hour, or never, to protect the display |
| Dim and slow down on battery | Dimmer, and half as much work, while unplugged |

<img alt="The Settings window" src="docs/images/settings.png" width="304">

## Battery

With **Dim and slow down on battery**, the screen saver is dimmer, coarser and draws half as often
while the computer is unplugged.

## License

MIT; see [LICENSE](LICENSE).

Copyright (c) 2026 CodeGator
