# Cloakpad

**English** · [Español](README.es.md)

### Hide your controller. Give games the one they understand.
**No double inputs. No telemetry.** [20-second demo video](docs/media/cloakpad-trailer.mp4)

Cloakpad is a Windows app that makes your gamepad work properly in any game, without the game seeing it twice:
it **hides your real controller and shows games a virtual one** (Xbox 360 or DualShock 4) with your settings applied.

<p align="center">
  <img src="docs/img/morfeo.webp" width="46%" alt="The controller drawing morphs from Switch Pro to Xbox to PlayStation: body, sticks, d-pad, buttons, bumpers and triggers move into place">
</p>
<p align="center"><sub>When Cloak turns on, the drawing morphs from <b>your controller</b> to <b>the controller games will see</b>: the shape, sticks, d-pad, buttons and triggers rearrange with an animation. (Real recording of the app.)</sub></p>

> **Status: version 0.1.0, in development.** Only really tested with a Switch Pro controller on Windows 11.
> See the [controller table](#supported-controllers) before expecting it to work with yours.

## Who is it for

You use a controller that many PC games handle badly (a Switch Pro, for example), or you see your controller
**twice** in a game (the real pad plus one emulated by Steam or another tool, and the inputs get mixed up). Also
if you want to tune dead zones, swap buttons or have different settings per game without touching each game.

## How it works, in three sentences

1. Cloakpad **hides your real controller** from other programs (using HidHide), so games cannot see it.
2. Cloakpad **creates a virtual controller** (using ViGEmBus), an Xbox 360 or a DualShock 4 of your choice, which
   is the only one games see.
3. Meanwhile it reads your real controller and forwards what you do to the virtual one, applying your settings
   (dead zones, swapped buttons...): you play as usual.

## Screenshots

<sub>Screenshots are in English; the app itself follows your language (8 available).</sub>

<p align="center">
  <img src="docs/img/principal-nintendo.png" width="31%" alt="Main screen with a Nintendo-style controller">
  <img src="docs/img/principal-xbox.png" width="31%" alt="Main screen with an Xbox-style controller">
  <img src="docs/img/principal-playstation.png" width="31%" alt="Main screen with a PlayStation-style controller">
</p>
<p align="center">
  <img src="docs/img/ajustes.png" width="32%" alt="Settings panel">
  <img src="docs/img/giroscopio.png" width="32%" alt="Gyro tab with the live view">
  <img src="docs/img/asistente.png" width="32%" alt="First-run wizard">
</p>

## Requirements

* **Windows 10 or 11** (64-bit). The only platform Cloakpad is distributed for.
* **[HidHide](https://github.com/nefarius/HidHide/releases/latest)**: hides the real controller. Free.
* **[ViGEmBus](https://github.com/nefarius/ViGEmBus/releases/latest)**: creates the virtual controller. Free.
* A controller connected **over a USB cable** or, experimentally, **over Bluetooth** (see
  [Supported controllers](#supported-controllers)). No PC controller talks Wi-Fi directly: wireless pads with a
  dongle (Xbox Wireless Adapter, 8BitDo 2.4G, Steam Controller...) show up as a USB device.
* WebView2 (ships with Windows 11 and current Windows 10; the installer downloads it if missing).

On first launch a wizard walks you through installing whatever is missing.

### A note on ViGEmBus

**ViGEmBus has been archived and unmaintained since November 2023** (its author retired it). What that means:

* Existing installs **keep working**, and the driver is still downloadable from its repository.
* It will receive no fixes. If a future Windows version breaks it, Cloakpad would be unable to create the virtual
  controller until a replacement exists. There is no fallback built in today.
* It is a third-party signed kernel driver: install it only from the official page linked above.

## Installation

There is no published release yet: for now, build from source (see [CONTRIBUTING.md](CONTRIBUTING.md)). Once there is
one, the installer will be an `.exe` that installs **without administrator rights**, for your user only (it downloads
WebView2 if it is missing), and the release will also be offered through `winget` and `scoop`. Every release will
publish a `SHA256SUMS.txt`; see [docs/RELEASE.md](docs/RELEASE.md).

On first launch the wizard checks for HidHide and ViGEmBus and offers **Install for me** for whatever is missing (see
[Privacy](#privacy) for exactly what that does).

Until the installer is signed with a code-signing certificate, Windows SmartScreen may warn about an unknown publisher:
check the SHA-256 and choose *More info → Run anyway*. We plan to apply for free open-source signing (SignPath
Foundation); until then, the warning is expected.

## Supported controllers

| Controller | Status | Notes |
|---|---|---|
| Nintendo Switch Pro (USB) | **Verified** with real hardware | Automatic stick-centre calibration |
| Nintendo Switch Pro (Bluetooth) | **Verified** with real hardware | Detection, buttons, gyro, rumble and automatic reconnection checked on a real pad |
| DualShock 4 (USB) | Experimental, **never tested with real hardware** | Written from the Linux driver documentation |
| DualSense and DualSense Edge (USB) | Experimental, **never tested with real hardware** | Same |
| DualShock 4 and DualSense (Bluetooth) | Experimental, **no hardware** | Reports 0x11 / 0x31 with CRC32, following `hid-sony` / `hid-playstation`; rumble disabled |
| Other generic HID gamepads | Experimental, **never tested with real hardware** | Parsed from the HID descriptor: d-pad, sticks and buttons 1-11 in the usual DirectInput order. Synthetic reports only |
| Joy-Con, GameCube adapter, Switch 2, DualShock 3, Steam Controller / Steam Deck | **Not supported** | Proprietary protocols; deliberately ignored |
| Xbox pads (XInput) | Not supported as input | Games already understand them; they are not detected |

The "Your controller" card shows whether the pad is on **USB** or **Bluetooth**. To diagnose a pad (especially over
Bluetooth) run `cloakpad-cli pad-info --probe` and, if something fails, send its output: it lists every game
device with VID:PID, path, bus and usage page, and shows which reports arrive during 2 seconds.
**Wi-Fi:** no PC controller speaks Wi-Fi directly; wireless pads with a USB dongle (Xbox Wireless Adapter, 8BitDo
2.4G, Steam Controller) appear as a USB HID/XInput device. HID ones are read by the generic reader; Xbox XInput pads
are not supported as input.

Virtual output: Xbox 360 (understood by almost every game) or DualShock 4 (PlayStation icons). An experimental
controller is labelled as such inside the app. **If you try one, tell us how it went** with the
[new controller template](.github/ISSUE_TEMPLATE/mando_nuevo.yml).

Other systems: Linux has ported code that is **experimental and ships no binaries** (it has never run against a real
kernel); macOS is **not supported**. Details in [docs/PLATAFORMAS.md](docs/PLATAFORMAS.md) (Spanish).

## Features

* Hide the real controller and emulate a virtual Xbox 360 or DualShock 4.
* Per-stick dead zone, outer zone and response curve; drift detector; centre calibration.
* Quick swaps (A↔B, X↔Y, sticks, triggers↔bumpers) and **full button remapping**.
* **Turbo** per button and **Shift layers** (a button that changes the map of the others).
* **Switch Pro gyroscope** turned into right-stick aiming or a mouse, with calibration and a live view.
  *Verified with a real Switch Pro over USB/Bluetooth:* scale within 8% on hand-made 90° turns, and all three axes confirmed
  (the accelerometer fixes the frame, the table-spin test confirms yaw). A guided test is included if you want to
  check yours: close Cloakpad and run `probar-giroscopio.bat` (or `probar-giro-mesa.bat` for a one-minute version).
  It leaves a report and a CSV in `logs\`, which you can re-analyse with `cloakpad-cli gyro-analyze`.
* **Advanced gyro aiming**: sensitivity in real units ("full in-game turn = N degrees of wrist"), right-stick or mouse
  output, hold-to-activate / disable-while-held on any button, a ratchet button that pauses the gyro, short-window
  smoothing, optional acceleration and flick stick (mouse output is exact, stick output is a short ramp approximation),
  with a live preview. Per profile and exportable. *The axes and scale are verified on a real Switch Pro; these new options
  have only been tested with synthetic motion so far.*
* **Rumble sent back to the controller**: the vibration games send reaches your Switch Pro (Xbox 360 output).
* **Battery** level on the main screen.
* **Per-game profiles**: Cloak turns on by itself while the game is running, with its own output and settings.
  For games that already use your controller's native gyro, a profile can say "use the controller directly"
  (Settings → Expert): Cloak pauses while that game is open.
* Live input monitor, a no-game test (Windows *Game Controllers*) and **diagnostics** (drivers, conflicting
  programs, whether the real controller is actually hidden).
* **Community profile library** with one-click import and automatic suggestions when a known game runs.
* **Install for me**: the wizard installs HidHide and ViGEmBus for you (signature-checked).
* Export and import settings as text; manual, previewable bug and compatibility reports (no telemetry).
* Start with Windows, system tray, single instance.
* Interface in 8 languages: es, en, pt-BR, fr, de, it, ja, zh-Hans.
* **Guaranteed restore**: if Cloakpad closes badly, the next launch makes your controller visible again.

### Profile library

Cloakpad ships a community profile library (`profiles/*.json`, bundled into the app, no network). Open
Settings → Profiles → Library to add one in a click; Cloakpad can also suggest a profile when it sees a known game
running. Use **Share** on any of your profiles to export it, and send it as a pull request. Entries are marked
"Untested" unless somebody really played with them: see [profiles/README.md](profiles/README.md).

## Privacy

* **No telemetry, no accounts, no auto-update.** Cloakpad never sends anything by itself.
* **The only network connection Cloakpad ever makes happens if, and only when, you press "Install for me"** in the
  setup wizard: it asks the GitHub API for the latest release of the official HidHide / ViGEmBus repository
  (`nefarius/HidHide`, `nefarius/ViGEmBus`), downloads that installer from GitHub, checks that it carries a valid digital
  signature from "Nefarius Software Solutions e.U." (and its SHA-256 when GitHub publishes one), and only then runs it,
  asking Windows for administrator permission. If the signature is not valid, nothing is run. It uses Windows' own
  `curl.exe` with a fixed allow-list of addresses, a size and time limit, and a temporary folder that is deleted
  afterwards. The "Download" button just opens the page in your browser instead.
* **Local log, never uploaded.** Cloakpad keeps a small event log (5 files × ~512 KB max) in `%APPDATA%\cloakpad\logs`:
  startup, controller connect/disconnect (model, VID:PID, USB/Bluetooth), Cloak on/off, driver status and errors. It
  never records key presses, stick values or window titles. If the app crashes, a `crash-*.txt` report is written
  there and the next launch offers to report it.
* **Feedback is manual and visible.** Settings → Expert → *Help and feedback* builds a report you can read in full
  before doing anything. User name, computer name, your user-folder paths and e-mail addresses are removed
  automatically; process and profile names are left out unless you tick a box. Nothing is sent by Cloakpad: you can
  copy the text, or open a pre-filled GitHub issue page **in your browser** (only `github.com/Braveras/cloakpad`
  issue templates are allowed) and paste it yourself. Details: [docs/FEEDBACK-Y-PRIVACIDAD.md](docs/FEEDBACK-Y-PRIVACIDAD.md).
* The window uses Microsoft WebView2 (a Windows component); its own network behaviour is outside Cloakpad's control.
* Settings are stored locally in `%APPDATA%\cloakpad`.
* What it does do, inherent to what it is: it reads your controller, lists running processes (for per-game profiles)
  and edits HidHide's hidden-device list. It always restores it when turned off.

## Troubleshooting

**I see the controller twice in a game.** Open Settings → Expert → **Run diagnostics**. Typical causes: Steam
Input is active (turn it off for that game), another controller tool is running (DS4Windows, reWASD, another
HidHide, some antivirus) or Cloak is off. The diagnostics tell you which, and sometimes offer a "Fix" button.

**The game sees no controller.** Make sure Cloak is **on**, that ViGEmBus is installed, and that the game supports
XInput (Xbox 360) or PlayStation controllers (depending on the chosen output). Under Settings → Expert, "Check in
Windows" opens *Game Controllers*, which must list the virtual controller. Some games only read controllers at
launch: start them after turning Cloak on.

**My real controller shows up nowhere, not even in Windows.** Settings → General → **Restore my controller now**.
If Cloakpad will not open: `cloakpad-cli hh-restore` (command-line tool in this repository) or, by hand, untick your
controller in the *Devices* tab of HidHide Configuration Client and turn off *Enable device hiding*.

**Windows SmartScreen warns when running the installer.** Normal for installers without a signing certificate;
see [docs/RELEASE.md](docs/RELEASE.md).

## Reporting a controller

Use the [new controller template](.github/ISSUE_TEMPLATE/mando_nuevo.yml): it asks for the model, VID:PID, how you
connect it, a screenshot of the live monitor and of the diagnostics, and what works and what does not. It is what
helps most to move a controller from "experimental" to "verified".

## Contributing

[CONTRIBUTING.md](CONTRIBUTING.md) · [SECURITY.md](SECURITY.md) · [How to translate](crates/cloakpad-app/ui/I18N.md)

## License

Cloakpad is distributed under the **MIT or Apache-2.0 license, at your option** ([LICENSE-MIT](LICENSE-MIT) and
[LICENSE-APACHE](LICENSE-APACHE)). The bundled Inter typeface has its own license (SIL OFL,
`crates/cloakpad-app/ui/fonts/OFL.txt`).

Cloakpad is not affiliated with Nintendo, Sony, Microsoft, Valve, or the authors of HidHide and ViGEmBus; the names
are trademarks of their owners and are used only to indicate compatibility.
