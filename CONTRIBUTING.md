# Contributing to Cloakpad

Thank you for helping. The project language is English (documentation, issues, pull requests and commit messages).

## Building

You need Windows 10/11, [stable Rust](https://rustup.rs) (MSVC) and WebView2. To run the engine for real you also
need HidHide and ViGEmBus (see the [README](README.md)).

```
cargo build --release -p cloakpad-app -p cloakpad-cli   # target\release\cloakpad-app.exe
cargo run -p cloakpad-cli -- list                       # detected controllers
cargo run -p cloakpad-cli -- selftest                   # creates virtual Xbox 360 and DS4 pads (no controller needed)
```

`selftest` creates virtual pads and `run` / `hh-restore` change HidHide's state: do **not** run them on your real machine
if you rely on it for gaming (use a spare PC or a VM). AI agents must never run them (see [AGENTS.md](AGENTS.md)).

Installer (NSIS) with [`tauri-cli`](https://tauri.app): `cargo install tauri-cli --version "^2" --locked`, then
`cargo tauri build` inside `crates/cloakpad-app`. Full process in [docs/RELEASE.md](docs/RELEASE.md).

## Tests

```
cargo test --workspace
```

They cover the pure logic (controller parsers, settings, policies, mappings). They do **not** cover HidHide, ViGEmBus
or real controllers: those are tested by hand. In the UI, `I18N.selfTest()` in the DevTools console checks the dictionaries.

## Structure

* `crates/cloakpad-core`: engine and platform layer (`platform/windows`, `platform/linux`).
* `crates/cloakpad-cli`: JSON command-line tool, headless daemon and MCP server (diagnostics, `hh-restore`; see [docs/automation.md](docs/automation.md)). Ships in the portable zip and the Scoop package, not in the installer.
* `crates/cloakpad-app`: Tauri application; the interface lives in `ui/` (dependency-free HTML/JS).

## Adding a language

Follow [`ui/I18N.md`](crates/cloakpad-app/ui/I18N.md): copy `en.js` to `ui/i18n/<code>.js` with **exactly the same
keys**, register the script in `index.html`, add the tray labels in `tray_labels()` (`src/main.rs`) and
check `I18N.selfTest()` (in CI: `node tools/check-i18n.js`). The "Install for me" strings are in `ui/i18n/install.js`.

## Adding a controller

1. A standard HID controller often already works through the **generic reader** (`generic.rs`). Before writing code,
   test it and open a [new controller report](.github/ISSUE_TEMPLATE/new_controller.yml).
2. If it needs its own protocol: add a pure parser in its own module (like `switch.rs` or `dualshock.rs`) that
   turns the input report into `PadState` (`pad.rs`), with **tests using sample reports**.
3. Register its VID/PID in `devices::model_for` and the model in `PadModel` (`pad.rs`).
4. A controller not tested with real hardware is documented as **experimental** in the UI and in the README.
5. If a controller cannot be supported yet, its VID/PID goes into `devices::NOT_YET` with the reason.

## Adding a profile to the library

The library (`profiles/*.json`, one file per entry) is embedded in the executable: the network effect is that anyone
can propose a per-game profile with a PR and everyone adds it with one click (*Settings > Profiles > Library*). The full
format is in [`profiles/README.md`](profiles/README.md). In short:

1. In Cloakpad, create the game's profile, tune it and play with it.
2. Press **Share** on the profile, *Library entry* tab, and save it as `profiles/<id>.json`.
3. Replace the `TODO` placeholders (description, author, notes): the validator rejects them while any remain.
4. `verified: true` **only** if you really tested it; then `notes` says what you tested and with which controller. Otherwise `verified: false`
   and `notes` starts with "Untested". No made-up "perfect" settings.
5. `match` = the process name in lowercase (Task Manager > Details). Without `match` it is a generic template.
6. `cargo test -p cloakpad-core library` validates **all** files in `profiles/`; any CI that runs `cargo test --workspace` checks it on every PR.

If you cannot make a PR, open an issue with the [new profile](.github/ISSUE_TEMPLATE/new_profile.yml) form.

## Rules

* Cloakpad does no telemetry and makes no network requests, with two opt-in exceptions: "Install for me" (`cloakpad-core/src/install.rs`, only when the button is pressed) and the update notice (`cloakpad-core/src/update.rs`, off by default; its Update button in `selfupdate.rs` downloads and runs an installer only after the user clicks it, hash-verified against the release's `SHA256SUMS.txt`), both using `curl.exe` and a closed list of addresses. Do not add others or network libraries.
* Any change that touches HidHide must be reversible (backup + restore).
* Keep changes small and focused; describe how you tested them (the [PR template](.github/PULL_REQUEST_TEMPLATE.md) helps).
