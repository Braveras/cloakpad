<h1 align="center">Cloakpad</h1>

<p align="center"><b>Hide your gamepad. Give games the one they understand.</b><br>No double inputs. No telemetry.</p>

<p align="center">
  <a href="https://github.com/Braveras/cloakpad/actions/workflows/ci.yml"><img src="https://github.com/Braveras/cloakpad/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-4de1c8" alt="Windows 10 and 11">
  <img src="https://img.shields.io/badge/license-MIT%20%2F%20Apache--2.0-8b7bff" alt="MIT or Apache-2.0">
  <img src="https://img.shields.io/badge/status-pre--release-orange" alt="Pre-release">
</p>

<p align="center">
  <img src="docs/img/morph.webp" width="62%" alt="The controller drawing morphs from Switch Pro to Xbox to PlayStation and back: shape, sticks, d-pad, buttons, bumpers and triggers move into place">
</p>
<p align="center"><sub>Real recording of the app: when Cloak turns on, your controller morphs into what games will see.</sub></p>

Cloakpad is a small Windows app that takes **any gamepad, hides it, and shows games a single virtual Xbox 360 or
DualShock 4** with your settings applied. Play with a pad the game does not understand, kill the "my controller shows up
twice" problem, and get per-game profiles, remapping, rumble and (where the pad has it) gyro aiming, all in one place.

> **Status: v0.1, pre-release.** The idea works for any gamepad, but so far only the **Nintendo Switch Pro controller
> (USB and Bluetooth)** is **verified on real hardware by the author**, and one **PowerA wired pad (USB)** was confirmed by a
> tester. DualShock 4, DualSense and other generic HID pads are implemented but **experimental**; Joy-Con and others are unsupported (see [supported controllers](docs/CONTROLLERS.md)).
> Platform: **Windows 10/11 (verified on Windows 11)**.

## Demo

<p align="center"><img src="docs/media/cloakpad-demo.webp" width="90%" alt="Cloakpad demo: a controller is hidden and replaced by a virtual Xbox 360 or DualShock 4"></p>
<p align="center"><sub>20-second tour (animated). [Download the MP4](docs/media/cloakpad-trailer.mp4) for sharing.</sub></p>

## How it works

<p align="center"><img src="docs/img/how-it-works.svg" width="92%" alt="Any gamepad is hidden by HidHide; Cloakpad reads it, applies your settings, and emits a virtual Xbox 360 or DualShock 4 controller to the game"></p>

## Screenshots

<p align="center">
  <img src="docs/img/main-nintendo.png" width="32%" alt="Main screen, Nintendo-style controller">
  <img src="docs/img/main-xbox.png" width="32%" alt="Main screen, Xbox-style controller">
  <img src="docs/img/main-playstation.png" width="32%" alt="Main screen, PlayStation-style controller">
</p>
<details>
<summary>More screenshots</summary>
<p align="center">
  <img src="docs/img/settings.png" width="32%" alt="Settings panel">
  <img src="docs/img/gyroscope.png" width="32%" alt="Gyro tab with the live view">
  <img src="docs/img/wizard.png" width="32%" alt="First-run wizard">
</p>
<sub>Screenshots are in English; the app follows your system language (8 available).</sub>
</details>

## Get started

1. Download the installer from the [releases page](https://github.com/Braveras/cloakpad/releases) (Cloakpad is still an
   early v0.x release; per-user, no administrator rights), or use Scoop:
   `scoop bucket add braveras https://github.com/Braveras/scoop-bucket` then `scoop install cloakpad`
   (winget is coming: the package is under review). You can also [build from source](CONTRIBUTING.md).
2. On first launch the wizard checks for [HidHide](https://github.com/nefarius/HidHide) and
   [ViGEmBus](https://github.com/nefarius/ViGEmBus) and offers **Install for me** for whatever is missing.
3. Plug in or pair your controller, pick what games should see, press **Turn on**.

More in [docs/INSTALL.md](docs/INSTALL.md) (requirements, SmartScreen, a note on ViGEmBus being archived).
The command-line tool and MCP server (`cloakpad-cli`) ship in the portable zip and the Scoop package, not in the installer.

## Highlights

- 🎮 **Any gamepad in, one virtual Xbox 360 or DualShock 4 out**, with your real pad hidden from every other program.
- 🧭 **Per-game profiles** that switch on by themselves while the game runs, plus a **community profile library** you can add to: **Share** any profile (preview first, then copy, save or open a prefilled GitHub issue; Cloakpad sends nothing) and import profiles others share.
- 🎯 **Gyro aiming** (pads with a gyro; verified on Switch Pro): real-world sensitivity, ratchet, hold-to-activate, flick stick, live preview. The advanced options (flick stick, ratchet, acceleration, units) were tested with synthetic input only, not yet in real games.
- 🔧 Dead zones and curves, full **remapping**, **turbo**, **Shift layers**, quick swaps, drift detector.
- 📳 **Rumble sent back** to your controller, battery level, USB and Bluetooth.
- 🛟 **Restore built in**: restored when you turn Cloak off or quit, automatically at next launch after a crash, and always one click away (*Restore my controller now*). Built-in diagnostics for the double-controller problem.
- 🌍 **8 languages**, 🔒 **no telemetry, no accounts**, open source (MIT or Apache-2.0).
- 🤖 **Scriptable**: JSON CLI, local control channel and an MCP server for AI agents ([docs/automation.md](docs/automation.md)); the CLI/MCP ships in the portable zip and Scoop, not the installer.

Everything in detail: [docs/FEATURES.md](docs/FEATURES.md).

## Supported controllers

| Controller | Status |
|---|---|
| Nintendo **Switch Pro**, USB and Bluetooth | ✅ **Verified** on real hardware (the only one so far) |
| DualShock 4, DualSense / Edge, other HID gamepads | 🧪 Experimental, never tested on real hardware |
| Joy-Con, GameCube adapter, Switch 2, DualShock 3, Steam Controller/Deck | ❌ Not supported |

Full table and diagnostics: [docs/CONTROLLERS.md](docs/CONTROLLERS.md). **Tried one that is not verified?** Tell us with the
[new controller template](https://github.com/Braveras/cloakpad/issues/new/choose): it is the fastest way to turn "experimental" into "verified".

## Privacy

No telemetry, no accounts, no auto-update, and Cloakpad never sends anything about you. The only network uses are:
the optional **Install for me** button (official HidHide/ViGEmBus installers from GitHub, signature-checked), Microsoft's
WebView2 bootstrapper (downloaded by the installer, not the app, only if WebView2 is missing), and an optional
**update notice** that is **off by default** (Settings > Expert): at most once a day it asks the GitHub API for the newest
release and, if there is a newer one, shows a banner. It sends no identifier and downloads nothing by itself: only if you
press **Update** does it download the installer, verify its SHA-256 against the release's `SHA256SUMS.txt`, quit cleanly and
run it (installer copies only; portable/Scoop copies open the release page). `cloakpad-cli update-check` only reports.
Logs stay on your PC; problem reports are manual, previewed and pasted by you.
Details: [docs/PRIVACY.md](docs/PRIVACY.md).

## Help and docs

[Troubleshooting](docs/TROUBLESHOOTING.md) · [Features](docs/FEATURES.md) · [Platforms](docs/PLATFORMS.md) ·
[Automation and AI](docs/automation.md) · [Release process](docs/RELEASE.md) · [Contributing](CONTRIBUTING.md) ·
[Security](SECURITY.md) · [Translate](crates/cloakpad-app/ui/I18N.md) · [Add a profile](profiles/README.md)

Linux has experimental, untested code and no binaries; macOS is not supported ([details](docs/PLATFORMS.md)).

## License

MIT or Apache-2.0, at your option ([LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE)). The bundled Inter font
keeps its own SIL OFL license. Cloakpad is not affiliated with Nintendo, Sony, Microsoft, Valve, or the authors of
HidHide and ViGEmBus; names are trademarks of their owners, used only to indicate compatibility.

<p align="center"><sub>English · <a href="README.es.md">Español</a></sub></p>
