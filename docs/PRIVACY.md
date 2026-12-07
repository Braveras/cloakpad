# Privacy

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
  issue templates are allowed) and paste it yourself. Details: [FEEDBACK-AND-PRIVACY.md](FEEDBACK-AND-PRIVACY.md).
* The window uses Microsoft WebView2 (a Windows component); its own network behaviour is outside Cloakpad's control.
  If WebView2 is missing, the **installer** (not the app) downloads Microsoft's WebView2 bootstrapper during setup
  (`webviewInstallMode` in `tauri.conf.json`); the portable zip and Scoop package do not do this.
* Settings are stored locally in `%APPDATA%\cloakpad`.
* What it does do, inherent to what it is: it reads your controller, lists running processes (for per-game profiles)
  and edits HidHide's hidden-device list. It restores it when you turn Cloak off or quit, and at next launch after a crash.

See also [FEEDBACK-AND-PRIVACY.md](FEEDBACK-AND-PRIVACY.md) for exactly what the local log and the problem reports contain.
