# Supported controllers

Cloakpad is built for any gamepad: it hides the real one and gives games a virtual Xbox 360 or DualShock 4. In practice, only the Switch Pro (by the author) and one PowerA wired pad (by a tester) are verified on real hardware so far; the others below are implemented but experimental.

| Controller | Status | Notes |
|---|---|---|
| Nintendo Switch Pro (USB) | **Verified** with real hardware | Automatic stick-centre calibration |
| Nintendo Switch Pro (Bluetooth) | **Verified** with real hardware | Detection, buttons, gyro, rumble and automatic reconnection checked on a real pad |
| DualShock 4 (USB) | Experimental, **never tested with real hardware** | Written from the Linux driver documentation. Rumble is not forwarded and the gyro is not read |
| DualSense and DualSense Edge (USB) | Experimental, **never tested with real hardware** | Same: rumble is not forwarded and the gyro is not read |
| DualShock 4 and DualSense (Bluetooth) | Experimental, **no hardware** | Reports 0x11 / 0x31 with CRC32, following `hid-sony` / `hid-playstation`; rumble not forwarded, gyro not read |
| PowerA wired pad (USB), reports itself as "Xbox One For Windows" (045E:02FF) | **Verified** by one tester (field report) | Detected, Cloak enabled and the virtual Xbox 360 created. Only this model over USB: other pads sharing that ID or other connections are not confirmed. The first start right after installing ViGEmBus showed `WinError(483)` and recovered on its own; Cloakpad now retries that automatically |
| Other generic HID gamepads | Experimental, **never tested with real hardware** | Parsed from the HID descriptor: d-pad, sticks and buttons 1-11 in the usual DirectInput order. Synthetic reports only. |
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
[new controller template](https://github.com/Braveras/cloakpad/issues/new?template=new_controller.yml).

Other systems: Linux has ported code that is **experimental and ships no binaries** (it has never run against a real
kernel); macOS is **not supported**. Details in [PLATFORMS.md](PLATFORMS.md).
