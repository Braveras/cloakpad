# Privacy

* **No telemetry, no accounts, no auto-update.** Cloakpad never sends anything about you. The only network uses are
  the three below: "Install for me", Microsoft's WebView2 bootstrapper if it is missing, and the optional update check
  (off by default).
* **"Install for me"** happens if, and only when, you press it in the
  setup wizard: it asks the GitHub API for the latest release of the official HidHide / ViGEmBus repository
  (`nefarius/HidHide`, `nefarius/ViGEmBus`), downloads that installer from GitHub, checks that it carries a valid digital
  signature from "Nefarius Software Solutions e.U." (and its SHA-256 when GitHub publishes one), and only then runs it,
  asking Windows for administrator permission. If the signature is not valid, nothing is run. It uses Windows' own
  `curl.exe` with a fixed allow-list of addresses, a size and time limit, and a temporary folder that is deleted
  afterwards. The "Download" button just opens the page in your browser instead.
* **Update check: optional, off by default** (Settings → Expert → *Update notice*). Only if you turn it on, at startup and
  at most once every 24 hours (plus the *Check now* button; `cloakpad-cli update-check` only reports), Cloakpad asks the GitHub API
  for the list of Cloakpad releases (`api.github.com/repos/Braveras/cloakpad/releases`), picks the highest `vX.Y.Z` tag
  (drafts ignored) and compares it with its own version. The request carries no identifier, no cookies and not even your
  version (generic `User-Agent: Cloakpad`); it uses the same hardened `curl.exe` mechanism as above (one fixed address,
  https only, no redirects, 10 s limit, size cap, defensive parsing) and failures are silent. If a newer version exists
  a small banner appears. **Nothing is downloaded unless you click *Update* in that banner.** Only then does Cloakpad
  download `Cloakpad_<version>_x64-setup.exe` and `SHA256SUMS.txt` of that release from `github.com/Braveras/cloakpad`
  (same hardened `curl.exe`, exact addresses, https only, redirects only to GitHub hosts, size cap), checks the installer's
  SHA-256 against the list (a mismatch deletes it and nothing runs) and its digital signature (releases are **not code-signed
  yet**; the banner says so, and an invalid signature is always refused), quits cleanly (Cloak off, HidHide restored) and
  runs the installer silently for your user, then starts the new version. If anything fails the current version keeps working
  and you get a link to download it manually. This only applies to copies installed with the installer; portable and Scoop
  copies just open the release page (*What's new*). There is no way to trigger it from the CLI, the MCP server or the
  control pipe. It stores only the time of the last check, the newest version it saw and the version you
  dismissed, in `settings.json`; importing a configuration can never turn it on.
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
