# Installing Cloakpad

## Requirements

* **Windows 10 or 11** (64-bit). The only platform Cloakpad is distributed for.
* **[HidHide](https://github.com/nefarius/HidHide/releases/latest)**: hides the real controller. Free.
* **[ViGEmBus](https://github.com/nefarius/ViGEmBus/releases/latest)**: creates the virtual controller. Free.
* A controller connected **over a USB cable or over Bluetooth** (see
  [Supported controllers](CONTROLLERS.md)). No PC controller talks Wi-Fi directly: wireless pads with a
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

Pick one, all from the [releases page](https://github.com/Braveras/cloakpad/releases) (Cloakpad is still an early v0.x release):

* **Installer**: `Cloakpad_<version>_x64-setup.exe`. It installs **without administrator rights**, for your user only
  (it downloads Microsoft's WebView2 bootstrapper if WebView2 is missing).
* **Portable zip**: `Cloakpad-portable-x64-<version>.zip`. Unzip anywhere and run `cloakpad-app.exe`.
* **Scoop**: `scoop bucket add braveras https://github.com/Braveras/scoop-bucket` then `scoop install cloakpad`
  (installs the portable zip, adds a Start menu shortcut and puts `cloakpad-cli` on your `PATH`).
* **winget**: not available yet; the package is under review
  ([microsoft/winget-pkgs#499353](https://github.com/microsoft/winget-pkgs/pull/499353)).
* You can also build from source (see [CONTRIBUTING.md](../CONTRIBUTING.md)).

Every release publishes a `SHA256SUMS.txt` so you can verify the download; see [RELEASE.md](RELEASE.md).

`cloakpad-cli` (the JSON command-line tool, the headless daemon and the MCP server, see [automation.md](automation.md))
ships in the **portable zip and the Scoop package**, not in the installer, which contains only the app.

On first launch the wizard checks for HidHide and ViGEmBus and offers **Install for me** for whatever is missing (see
[Privacy](PRIVACY.md) for exactly what that does).

Until the installer is signed with a code-signing certificate, Windows SmartScreen may warn about an unknown publisher:
check the SHA-256 and choose *More info → Run anyway*. We plan to apply for free open-source signing (SignPath
Foundation); until then, the warning is expected.
