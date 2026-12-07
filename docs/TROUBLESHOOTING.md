# Troubleshooting

**I see the controller twice in a game.** Open Settings → Expert → **Run diagnostics**. Typical causes: Steam
Input is active (turn it off for that game), another controller tool is running (DS4Windows, reWASD, another
HidHide, some antivirus) or Cloak is off. The diagnostics tell you which, and sometimes offer a "Fix" button.

**The game sees no controller.** Make sure Cloak is **on**, that ViGEmBus is installed, and that the game supports
XInput (Xbox 360) or PlayStation controllers (depending on the chosen output). Under Settings → Expert, "Check in
Windows" opens *Game Controllers*, which must list the virtual controller. Some games only read controllers at
launch: start them after turning Cloak on.

**My real controller shows up nowhere, not even in Windows.** Settings → General → **Restore my controller now**.
If Cloakpad will not open: `cloakpad-cli hh-restore` (the command-line tool, included in the portable zip and the Scoop package; not in the installer) or, by hand, untick your
controller in the *Devices* tab of HidHide Configuration Client and turn off *Enable device hiding*.

**Windows SmartScreen warns when running the installer.** Normal for installers without a signing certificate;
see [RELEASE.md](RELEASE.md).

## Reporting a controller

Use the [new controller template](https://github.com/Braveras/cloakpad/issues/new?template=new_controller.yml): it asks for the model, VID:PID, how you
connect it, a screenshot of the live monitor and of the diagnostics, and what works and what does not. It is what
helps most to move a controller from "experimental" to "verified".
