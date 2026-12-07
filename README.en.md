# Cloakpad

[Español](README.md) · **English**

Cloakpad is a Windows app that makes your gamepad work properly in any game, without the game seeing it twice.

> **Status: version 0.1.0, in development.** Only really tested with a Switch Pro controller on Windows 11.
> See the [controller table](#supported-controllers) before expecting it to work with yours.

![Main screen](docs/img/principal-nintendo.png)

## How it works, in three sentences

1. Cloakpad **hides your real controller** from other programs (using HidHide), so games cannot see it.
2. Cloakpad **creates a virtual controller** (using ViGEmBus), an Xbox 360 or a DualShock 4 of your choice, which is the only
   one games see.
3. Meanwhile it reads your real controller and forwards what you do to the virtual one, applying your settings
   (dead zones, swapped buttons...): you play as usual.

Typical use: a controller many PC games handle badly (e.g. Switch Pro), or the "double controller" problem
(the real pad plus an emulated one from Steam or another tool).

## Requirements

* **Windows 10 or 11** (64-bit). The only supported platform; the only one with binaries.
* [HidHide](https://github.com/nefarius/HidHide/releases/latest) and [ViGEmBus](https://github.com/nefarius/ViGEmBus/releases/latest) (both free).
  **ViGEmBus has been archived and unmaintained since November 2023.** Existing installs keep working, but it
  will receive no fixes, and a future Windows update could break it. There is no fallback today.
* A controller connected **over a USB cable** (Bluetooth is not supported).

## Supported controllers

| Controller | Status |
|---|---|
| Nintendo Switch Pro (USB) | **Verified** with real hardware |
| DualShock 4, DualSense / Edge (USB) | Experimental, **never tested with real hardware** |
| Other generic HID gamepads | Experimental, **never tested with real hardware** (synthetic reports only) |
| Joy-Con, GameCube adapter, Switch 2, DualShock 3, Steam Controller/Deck | **Not supported** |

Linux: ported code exists but is **experimental, untested at runtime, no binaries**. macOS: **not supported**.
See [docs/PLATAFORMAS.md](docs/PLATAFORMAS.md) (Spanish).

## Privacy

No telemetry, no accounts, no auto-update. Cloakpad makes no network requests: the only external thing is opening
one of two download pages (HidHide / ViGEmBus) **in your browser** from a fixed allow-list when you click "Download"
in the wizard. Settings are stored locally in `%APPDATA%\cloakpad`.

## Troubleshooting

* **Controller seen twice:** Settings -> Expert -> *Run diagnostics* (Steam Input, other controller tools, Cloak off).
* **Game sees no controller:** make sure Cloak is *on* and ViGEmBus is installed; start the game after turning Cloak on.
* **Real controller disappeared:** Settings -> General -> *Restore my controller now* (or `cloakpad-cli hh-restore`).

## Reporting a controller

Use the [new controller template](.github/ISSUE_TEMPLATE/mando_nuevo.yml) (model, VID:PID, connection, screenshots of
the live monitor and diagnostics, what works).

## License

Cloakpad is dual-licensed under **MIT or Apache-2.0, at your option** ([LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE)). The bundled Inter font keeps its own SIL OFL license.
