# Feedback, logs and privacy

**Cloakpad has no telemetry and makes no network requests except the opt-in "Install for me" download, the WebView2
bootstrapper (installer only, if missing) and the optional update check (off by default; its *Update* button downloads and runs the installer only after you click it, verified against the release's SHA256SUMS.txt)** (see
[PRIVACY.md](PRIVACY.md)). Everything in this document happens on your computer; the only thing that can leave it is what
you decide to copy and paste into a GitHub issue, after seeing all of it.

## What is logged and where

A local log, always on, in `%APPDATA%\cloakpad\logs\` (Linux: `~/.config/cloakpad/logs/`):

| File | Contents |
|---|---|
| `cloakpad.log` (+ `cloakpad.1.log` … `cloakpad.4.log`) | Events, one line per event, with a UTC timestamp and a level of `INFO` / `WARN` / `ERROR`. Rotation: at most 5 files of ~512 KB (the oldest is deleted automatically). |
| `crash-YYYYMMDD-HHMMSS.txt` | Crash report: message, location and *backtrace* of the internal failure. The 5 most recent are kept. |
| `running.flag` | "Session in progress" marker. It is deleted on a normal exit; if it is still there at startup, the previous session ended badly. |

**What is recorded:** startup and version; Windows; controllers that appear or disappear (model, VID:PID and USB /
Bluetooth connection type); opening the controller; Cloak turned on / off (with the chosen output) and its errors; HidHide
and ViGEmBus status; restores (including the one after a previous crash); errors reading or writing the controller and
saving settings; failed stick or gyroscope calibrations; unexpected closes detected.

**What is not recorded:** button presses or stick positions, window titles, the content of anything you type. Profile/process
names only appear when a per-game profile turns Cloak on, and always between `[[proc:…]]` markers, so they can be
left out when sharing a report (see below). The log folder opens from **Settings → Expert → Help and feedback → Open logs
folder**; you can read, copy or delete those files whenever you want.

Log times are UTC (they end in `Z`).

## Unexpected closes

If Cloakpad crashes because of an internal error, a *panic hook* writes `crash-*.txt` and notes it in the log. On the next
start the application detects that the previous session ended badly (with a report, or without one if the process
vanished abruptly) and shows a notice with **Report what happened**. A Windows shutdown or restart does not count as an
unexpected close. The notice sends nothing: it only opens the same report dialog described below.

## The "report bundle"

**Settings → Expert → Help and feedback → Report a problem** generates a text with:

* Cloakpad and Windows versions, and whether HidHide / ViGEmBus respond;
* the detected controllers (VID:PID, connection type, model);
* a **summary** of settings (values, not names): output, rumble, sticks, number of remaps, gyroscope, number of
  profiles. **Profile and process names are left out** unless you tick "Include process and profile names";
* the diagnostics result;
* if there was an unexpected close, the `crash-*.txt` report;
* the last 150 log lines.

**Automatic redaction** before it is shown: your Windows user name and the computer name (as whole words, from 3
characters), the path of your user folder (`%USERPROFILE%`, also any `Users\<name>` or `/home/<name>`) and email
addresses. It is a help, not a guarantee: **the dialog shows you the full, exact text**, and you must read it before
sharing it. (The report text is generated in a single fixed language so maintainers can read it the same way whatever
language the interface uses.)

## How to report (the browser and you do everything)

1. Press **Report a problem** (or **Report what happened** in the unexpected-close notice). You will see the preview.
2. **Copy to clipboard** if you want to use the text elsewhere.
3. **Open issue on GitHub**: copies the report to the clipboard and opens, in **your browser**, the
   `app_report.yml` template of `github.com/Braveras/cloakpad` with a **short summary** already written (URLs have a length
   limit; that is why the full text goes through the clipboard). Paste with **Ctrl+V** into the "Report bundle" field,
   review it and press "Submit" yourself. If you do not press it, nothing is sent.
4. **Report my controller's compatibility**: the same, but it fills in the `new_controller.yml` template with model, VID:PID,
   connection type, output and what the app detects. What only you know (what works, screenshots) will be missing.

## Why this is not telemetry

* Cloakpad includes no network library. The only network code is `install.rs` (only when you press "Install for me" in
  the setup wizard), `update.rs` (the optional update check, off by default) and `selfupdate.rs` (its *Update* button, only on click); all run Windows' own
  `curl.exe` against a closed list of addresses. The interface can only open a closed list of addresses in the browser
  (`launch::ALLOWED_URLS`, `issue::is_allowed` and `update::is_release_page`): the two download pages for HidHide and
  ViGEmBus, a Cloakpad release page with a strict `vX.Y.Z` tag, and
  `github.com/Braveras/cloakpad/issues/new?template=…` with a template and fields from a fixed list, encoded values and
  bounded length. Any other address is rejected (there are tests).
* The connection to GitHub is made by the browser, at your request, showing you the page before anything is sent.
* Nothing is uploaded in the background, not even the logs.

## For developers

* Code: `cloakpad-core/src/applog.rs` (log, rotation, panic hook, bad-close detection), `redact.rs`
  (redaction), `report.rs` (report bundle and compatibility template), `issue.rs` (GitHub URL and closed list).
  App commands: `crates/cloakpad-app/src/feedback.rs`. Interface: the "Help and feedback" section and
  `ui/feedback.js` (with the `fb.*` strings in the 8 languages).
* To log something: `applog::info/warn/error(...)`. **Do not log user input or window titles.** A process or profile
  name goes through `applog::proc_tag(name)`.
* The URL field names must match the `id`s in `.github/ISSUE_TEMPLATE/*.yml`: a test checks it
  (`issue::tests::fields_match_the_github_templates`). If you change a template, update `issue::TEMPLATES`.
* End-to-end test of the panic hook: `cargo test -p cloakpad-core panic_hook_e2e -- --ignored`.
