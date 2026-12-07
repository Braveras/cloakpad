# Platforms

**Owner's decision:** only **Windows** is distributed. Linux exists as **experimental code, with no binaries and no
installer**, and macOS is **neither supported nor distributed**.

| System | Status | Distribution | Hiding the physical controller | Virtual controller |
|---|---|---|---|---|
| Windows 10/11 | Supported, verified on Windows 11 (Switch Pro verified; every other controller experimental) | NSIS installer (see [RELEASE.md](RELEASE.md)) | HidHide (IOCTL) | ViGEmBus |
| Linux | **Experimental**: ported and checked with `cargo check`, **never run against the kernel or with real controllers** (see "What still needs verifying") | **No binaries**: source only, at your own risk | evdev `EVIOCGRAB` | uinput (`/dev/uinput`) |
| macOS | **Not supported** (the code compiles, but everything returns a clear error) | **Not distributed** | — | — |

macOS: "macOS is not supported yet: there is no standard way to create a virtual controller without a signed
driver." Creating a virtual controller there requires a DriverKit extension signed with an Apple entitlement;
there are no plans to do it.

The Windows installer (`cargo tauri build`) is the only artifact that is published. The interface texts and the
README describe the Windows flow (HidHide + ViGEmBus); on Linux some notices do not apply.

## Architecture

Everything that depends on the operating system lives in `crates/cloakpad-core/src/platform/`. The engine
(`engine.rs`) and the pure logic (`policy`, `tuning`, `settings`, `pad`, `output` —reports—, the
`switch`/`dualshock`/`generic` parsers) know nothing about the platform. `lock`, `launch`, `autostart`, `procs` and
`cloak` are thin facades over `platform`.

```
platform/
  mod.rs        contract (Hider and VirtualGamepad traits + common functions) and backend selection by cfg
  paths.rs      settings folder (APPDATA on Windows; XDG on Linux), pure functions
  windows/      HidHide, ViGEmBus, Toolhelp/EnumWindows, registry, mutex, rundll32/joy.cpl, probe
  linux/        abi (ioctl/uinput), mapping (PadState→evdev), ids (sysfs), procinfo (/proc), desktop (autostart),
                udev (rule and messages); and only with cfg(linux): hide, virtual_pad, system, sys, backend
  unsupported.rs  any other system (macOS…)
```

The contract (same signatures in every backend; the compiler checks it): `Hider`/`HideGuard`,
`VirtualGamepad`/`VirtualPad`, `hider_ready`, `virtual_check`/`virtual_ready`, `has_pending_backup`/`restore`/
`restore_forced`, `running_exes`, `visible_apps`, `autostart_*`, `InstanceLock`/`focus_primary`,
`open_url_unchecked`, `open_game_controllers`, `config_dir`, `backend_checks`, `visibility_checks`,
`instance_id_from_hid_path`/`device_key`/`is_virtual`, `status_report`, `HIDER_NAME`/`VIRTUAL_NAME`.

The code in `platform::linux` that only uses the standard library is compiled **on Windows too**, so its tests can
be run here. Per-platform dependencies are in `Cargo.toml` (`vigem-client` and `windows-sys` on Windows only;
`libc` on Linux only).

Test cfg: `RUSTFLAGS="--cfg cloakpad_force_unsupported"` forces the `unsupported` backend on any system (this is
how we check that it compiles without a macOS machine at hand).

## Linux

### Build requirements

* Core and CLI: `build-essential pkg-config libudev-dev` (hidapi with the hidraw backend).
* Application (Tauri 2): additionally `libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libssl-dev libxdo-dev
  libayatana-appindicator3-dev`. **`libayatana-appindicator3` is also needed at runtime** for the tray icon; if it
  is missing, Cloakpad starts without a tray (the `tray-icon` panic is caught in `main.rs`).
  On GNOME the "AppIndicator" extension is also needed to see the icon.

```
cargo build --release -p cloakpad-cli -p cloakpad-app
```

### Permissions (udev, uinput)

Cloakpad needs to: write to `/dev/uinput` (create the virtual controller), open the controller's `/dev/input/event*`
(grab it) and `/dev/hidraw*` (read it). The rule is in [`packaging/linux/99-cloakpad.rules`](../packaging/linux/99-cloakpad.rules)
and uses `TAG+="uaccess"`: it grants access to the user of the active graphical session, without adding them to groups.

```
sudo cp packaging/linux/99-cloakpad.rules /etc/udev/rules.d/
sudo udevadm control --reload-rules && sudo udevadm trigger
echo uinput | sudo tee /etc/modules-load.d/uinput.conf && sudo modprobe uinput   # if /dev/uinput does not exist
```

Then unplug and reconnect the controller. For a controller not listed in the rule, add a line with its VID/PID
(`lsusb`). The application's diagnostics check access to `/dev/uinput`, evdev and hidraw and, if one fails, show
which rule to install.

### How it works (and its limits)

* **Hiding = `EVIOCGRAB`** on all of the controller's evdev nodes (the controller itself, plus touchpad/sensors if
  present). While the grab lasts, the kernel delivers events only to Cloakpad. Cloakpad keeps reading the controller
  through **hidraw** with hidapi (the grab does not affect it). *Restoring = releasing the grab*; it is released
  automatically when the process dies, even with `kill -9`. Advantage over HidHide: **an abrupt shutdown leaves
  nothing modified**, so there is no backup to restore (`has_pending_backup()` is always `false`).
* **Important limit:** `EVIOCGRAB` does not remove the device from the list or block `/dev/hidraw*`. Programs that
  read the controller through hidraw (SDL with the HIDAPI driver for DualShock/DualSense/Switch Pro, Steam Input)
  **may still see it**, and a game may enumerate the physical (silent) controller first and pick it. Mitigations:
  disable Steam Input for that game, or launch with `SDL_JOYSTICK_HIDAPI=0` or
  `SDL_GAMECONTROLLER_IGNORE_DEVICES=0xVID/0xPID`. Fully hiding it would require a helper with root privileges
  (chmod/bind-mount of the node), which is not implemented.
* **Virtual controller = uinput**, using the classic interface (`uinput_user_dev`), with the exact VID/PID, name and
  capabilities of an Xbox 360 (`045e:028e`, "Microsoft X-Box 360 pad") or a DualShock 4 (`054c:09cc`). The mapping
  table is documented in `platform/linux/mapping.rs`. A tricky detail: in evdev the Xbox X button is `BTN_X` = 0x133
  (which the kernel also calls `BTN_NORTH`) and Y is `BTN_Y` = 0x134 (`BTN_WEST`); those codes are used for the
  Xbox 360.
* **Device identity:** a controller's id is `<sysfs parent>/<HID device>`
  (e.g. `1-2:1.0/0003:054C:09CC.0005`); its nodes are derived from it in
  `/sys/bus/hid/devices/<hid>/input/input*/event*`. Virtual controllers (uhid, `/sys/devices/virtual/`) are
  excluded from the list.
* **Processes and per-game profiles:** `/proc/*/exe`, `argv[0]` and `comm` are read, and names are normalized the
  same way as on Windows (lowercase + `.exe`). Windows games under **Wine/Proton** show up as `name.exe` in
  `/proc/<pid>/cmdline` (the `exe` is `wine64-preloader`); that name is used, so an `eldenring.exe` profile works
  the same with Steam/Proton. The "open applications" list cannot enumerate windows (there is no portable API on
  X11/Wayland): it offers Wine/Proton processes and those from Steam/Heroic/Lutris/GOG libraries.
* **Autostart:** `~/.config/autostart/cloakpad.desktop` (honors `$XDG_CONFIG_HOME` and `$APPIMAGE`).
* **Single instance:** `flock` on `$XDG_RUNTIME_DIR/cloakpad.lock` (the kernel releases it when the process dies).
  The second instance cannot bring the first to the front (Wayland does not allow it): it simply exits.
* **URLs:** `xdg-open`, with the same closed list. **"Game controllers":** there is no `joy.cpl`; `jstest-gtk` is
  opened if installed, otherwise it explains how to install it.
* **Settings:** `$XDG_CONFIG_HOME/cloakpad` or `~/.config/cloakpad`.

### What still needs verifying (it could not be done on the development machine, which is Windows)

It was checked with `cargo check --target x86_64-unknown-linux-gnu` (with the hidapi build script replaced by an
empty one, because there is no cross C toolchain), and all tests of the pure parts run on Windows. **The code that
talks to the kernel has never been run:** evdev grab, uinput, flock, xdg-open, real `/proc` and sysfs reads, nor the
diagnostics. It has not been tested with real controllers either (the DualShock 4 mapping is written from the
`hid-sony` driver, from memory). Some UI texts are still written for Windows (installing HidHide/ViGEmBus, "Windows
game controllers"); on Linux those notices do not apply.

### Testing on Linux

```
cargo test --workspace                       # pure tests + the Linux-specific ABI ones
cargo run -p cloakpad-cli -- hh-status       # evdev/uinput access status
cargo run -p cloakpad-cli -- selftest        # creates an Xbox 360 and a DualShock 4 via uinput and reads the events back (no controller needed)
cargo run -p cloakpad-cli -- list            # controllers detected through hidraw
cargo run -p cloakpad-cli -- run 20 xbox360  # with a controller connected: hides, emulates and prints the state every second
```

With `run` active: `evtest` on the physical controller's node must show no events (grabbed), while `evtest` on
"Microsoft X-Box 360 pad" must. `jstest-gtk` (or `sudo libinput debug-events`) shows the virtual one. If you see the
physical controller twice in a game, that is the hidraw limit explained above.

## Connection: USB, Bluetooth and Wi-Fi

* `DeviceInfo.bus` (`Usb | Bluetooth | Unknown`, `pad::Bus`): deduced first from the path / Instance ID (Windows:
  `BTHENUM`, the HID profile UUID `{00001124-0000-1000-8000-00805f9b34fb}` or `HID\VID_`; Linux: `/0005:` is
  Bluetooth, `/0003:` is USB) and, if that is inconclusive, from hidapi 2.6's `bus_type()`. The interface shows it
  under "Your controller".
* **Switch Pro over Bluetooth** (implemented and **verified with a real controller**: detection, buttons, gyroscope,
  rumble and reconnection): no `0x80` commands; 49-byte output report `0x01` (counter, neutral rumble, subcommand
  `0x03` = `0x30`), then `0x48` (rumble), `0x30` (player light), `0x40` (IMU) and the SPI read; report `0x30` with
  the same offsets as over USB; rumble through report `0x10`. If the controller comes back in simple mode (`0x3F`),
  the command is repeated. Source: dekuNukem, `bluetooth_hid_notes.md`, `imu_sensor_notes.md`.
* **DualShock 4 / DualSense over Bluetooth** (experimental, no hardware): enabled by reading feature report `0x05`;
  78-byte reports `0x11` (offsets +2) and `0x31` (+1) with CRC32 (seed `0xA1` for input, `0xA2` for output). Source:
  `hid-sony.c` and `hid-playstation.c`. PlayStation rumble is still disabled.
* **HidHide**: all of the controller's HID collections are hidden (`DeviceInfo.all_ids`, same `device_key`); a USB
  and a Bluetooth controller of the same model have different Instance IDs and are not confused. Reconnection after
  the controller goes to sleep is handled by the engine (scan every 1-2 s, same as over USB).
* **Wi-Fi**: no PC controller speaks Wi-Fi directly. Wireless ones with a USB dongle (Xbox Wireless Adapter,
  8BitDo 2.4G, Steam Controller) show up as USB HID/XInput: the HID ones are read by the generic reader; Xbox
  XInput ones are not supported as input.
* Diagnostics: `cloakpad-cli pad-info [--probe]`.

## Windows

No behavior changes: HidHide + ViGEmBus, backup of the HidHide lists in `%APPDATA%\cloakpad\hidhide-backup.txt`
(restored after an abrupt shutdown), named mutex, `Run` registry key, visibility test from a copy of the executable
in `%TEMP%`.
