# AGENTS.md

Guide for AI coding agents (and humans in a hurry) working on Cloakpad. Project summary: [llms.txt](llms.txt).
User-facing docs: [README.md](README.md). Automation surface: [docs/automation.md](docs/automation.md).

## What this is

A Rust workspace that hides any physical game controller (HidHide on Windows, evdev grab on Linux) and presents a virtual
Xbox 360 / DualShock 4 (ViGEmBus / uinput), with per-game profiles, button/stick/gyro tuning and a profile library.
Windows is the primary target. No telemetry. The only network uses are opt-in: `install.rs` ("Install for me"), the WebView2 bootstrapper (installer only, if missing) and `update.rs` / `selfupdate.rs` (optional new-version notice, off by default, and its Update button).

## Architecture map

```
crates/cloakpad-core/src
  engine.rs      One worker thread owns the hider and the virtual pad; the UI/CLI talk to it over an mpsc channel and
                 read a Snapshot. Emulation is a guard object: dropping it unplugs the pad and restores HidHide.
  policy.rs      Decides "should Cloak be active, with which output/tuning" (button + per-game profiles). Pure.
  settings.rs    settings.json (atomic save, sanitize on load). Settings, Tuning, Profile, ControlSettings.
  tuning.rs gyro.rs rumble.rs   Pure signal processing applied before the virtual pad.
  pad.rs devices.rs switch.rs dualshock.rs generic.rs   Controller parsing (pure, tested with sample reports).
  library.rs     profiles/*.json embedded at build time (build.rs); strict validation; search; import.
  control/       Local control channel (see below): mod.rs protocol, backend.rs, pipe.rs, schema.rs, tests.rs.
  diag.rs report.rs applog.rs redact.rs   Diagnostics, redacted support report, rotating log, crash reports.
  install.rs     "Install for me": network code (curl.exe, closed URL list, signature check).
  update.rs      Optional update notice (off by default, `updates.check_enabled`): one allow-listed GitHub API URL via the same
                 curl.exe hardening; reads the releases list. Banner "What's new" opens the release page.
  selfupdate.rs  The banner's "Update" button: downloads Cloakpad_<ver>_x64-setup.exe + SHA256SUMS.txt (allow-listed URLs,
                 github hosts only for redirects), checks the SHA-256 (and Authenticode: unsigned allowed while
                 `REQUIRE_SIGNATURE` is false), then a detached PowerShell helper runs it `/S` after the app quit normally and
                 starts the new version. Only for NSIS-installed copies (`install_location_ok`); others open the release page.
                 Only from an explicit click in the app (`app/src/update.rs::update_install`): NEVER add it to the CLI, MCP or control whitelist.
  platform/      One backend per OS: windows (HidHide IOCTL, ViGEm, named mutex), linux, unsupported.
crates/cloakpad-cli/src   main.rs (dispatch), out.rs (--json envelope, exit codes), client.rs (pipe client + offline
                          fallback), local.rs (offline backend), cmds.rs, daemon.rs, mcp.rs (+ mcp/tests.rs), gyro_*.rs
crates/cloakpad-cli/tests cli.rs (black-box CLI + daemon + MCP), schemas.rs (JSON Schema checks)
crates/cloakpad-app       Tauri v2 app. src/main.rs (commands, tray), control.rs (pipe on/off), library.rs, feedback.rs.
crates/cloakpad-app/ui    index.html (all UI code, no framework), i18n/*.js (8 languages), feedback.js.
profiles/                 Profile library, one JSON per entry. docs/schema/ JSON Schemas. tools/check-i18n.js.
```

Local control channel: `Backend` trait (`control/backend.rs`) with `EngineBackend` (real) and `SimBackend` (tests and
`daemon --simulate`); `control::dispatch` validates and routes the closed command whitelist; `control/pipe.rs` is the
Windows named-pipe transport with an explicit current-user-only DACL; the MCP server (`cli/src/mcp.rs`) is an adapter
over the same commands. Security rules are in docs/automation.md: do not widen the whitelist, do not add file paths or
program execution, keep it off by default in the app.

## Build, test, lint

```
cargo build -p cloakpad-cli -p cloakpad-app          # debug exes in target/debug
cargo test --workspace                               # must pass; also what CI runs
node tools/check-i18n.js                             # i18n self test (CI runs it); needs only Node
cargo clippy --workspace --all-targets               # optional, not enforced by CI
UPDATE_SCHEMAS=1 cargo test -p cloakpad-cli --test schemas   # regenerate docs/schema/*.json after changing settings/library types
```

`cargo test` does not cover HidHide, ViGEmBus or real controllers; those are verified by hand.

## Conventions

* **Language**: code, comments, commit messages, logs and docs you add are in **English**. UI strings go through i18n in
  the 8 languages (`en.js` is the source of truth; Spanish lives only in `es.js` and `README.es.md`). Messages emitted by
  Rust are English sentences; the UI translates them by matching the `m.*`/`d.*` templates of `en.js`
  (`node tools/check-i18n.js` fails if a Rust message has no translation).
* **Commits**: Conventional Commits (`feat:`, `fix:`, `docs:`, `test:`, `refactor:`, `chore:`), small and focused.
  Describe how you tested. Do not push unless asked.
* **Minimal impact**: do not reformat files you are not changing. `crates/cloakpad-app/gen/schemas/*.json` is rewritten by
  the Tauri build: never commit those changes.
* **Never touch HidHide or Cloak on a real machine while testing** (no `hh-restore`, `run`, `selftest`, no real `set_enabled`).
  Anything that touches HidHide must be undoable (backup + restore). Only the engine thread talks to HidHide (it allows
  one handle).
* **No new network access**, no new network crates (only `install.rs`, `update.rs` and `selfupdate.rs` exist; the app downloads and runs an installer ONLY after the user clicks Update, hash-verified against the release's `SHA256SUMS.txt`). `updates` is never part of the settings import/export, like `control`.
* New UI strings: add them to a NEW file under `ui/i18n/` (see `control.js`, `install.js`, `gyro2.js`) for all 8
  languages with the same `{placeholders}`, and add one `<script>` tag in `index.html`. `node tools/check-i18n.js` must pass.
* Machine-readable CLI output goes through `out::ok` / `out::fail`; exit codes are documented and stable.

## Verifying the UI (CDP) without touching the user's data

The UI is a WebView2 page; drive it with the Chrome DevTools Protocol against a **copy** of the debug exe:

1. `cargo build -p cloakpad-app`, then copy `target/debug/cloakpad-app.exe` to a scratch folder and patch the single-instance
   mutex name inside the copy with a **same-length** string (the name `CloakpadSingleInstance` appears once), so it never
   collides with the user's real Cloakpad. (Binary replace, for example with a 5-line Python script.)
2. Launch the copy with a temporary environment: `APPDATA=<tmp>` (settings and logs), `WEBVIEW2_USER_DATA_FOLDER=<tmp>` (the
   real WebView `localStorage` must not be used), `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=<port>`,
   and `CLOAKPAD_CONTROL_ID=<unique>` so the control pipe has a test name.
3. `GET http://127.0.0.1:<port>/json` gives the page's `webSocketDebuggerUrl`. Node 22 has a global `WebSocket`, so a 30-line
   script can `Runtime.evaluate` and `Page.captureScreenshot` with no dependencies. UI code is in one IIFE: use
   `document.getElementById(...)` and `window.__TAURI__.core.invoke('command', {...})`, not the local `$`.
4. Close what you opened: stop the copy **by its PID** (`taskkill /PID <pid> /T /F`), never by name, and clean the temp folders.
   Do not leave extra tabs open.

Only read-only control commands against an instance with a real engine; state-changing commands go to
`cloakpad-cli daemon --simulate`.

## Known traps

* The first-run **wizard** is a modal over everything with a fresh `APPDATA`; close it (`.dclose` button) before taking screenshots.
* **Backslashes** in tool/shell arguments get lost easily: use `/` in paths, write files with a file tool, and in
  PowerShell 5.1 pass `ctl` arguments as `key=value` (inline JSON loses its quotes).
* The app and the CLI exclude each other with a named mutex (`InstanceLock`): `daemon`, `run`, `hh-restore`, `gyro-test` and the
  app can not run at the same time (exit code 5). Offline `diag` takes the lock briefly and opens HidHide read-only.
* `Settings::load` moves a corrupt `settings.json` aside; read-only code should use `Settings::read_only`.
* `windows_subsystem = "windows"` hides the app's console in release builds; use the CLI for anything that prints.
* The engine's `Snapshot.message` is user-facing English text (translated by the UI); do not parse it (use the structured fields).
* Git on Windows prints LF/CRLF warnings; they are harmless. Schema tests normalise line endings.
* Adding a field to `Settings`/`Tuning`/`Profile`/library `Entry`: it needs `#[serde(default)]`-compatible defaults, the schema
  files regenerated (see above) and, if the UI exposes it, i18n strings.
