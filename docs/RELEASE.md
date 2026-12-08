# Release process (Windows)

Only the Windows installer (NSIS) and a portable zip are published. Linux has no binaries and macOS is not distributed
(see [PLATFORMS.md](PLATFORMS.md)).

Summary: **commit → tag `vX.Y.Z` → `git push --tags` → the `release.yml` workflow does the rest** (builds,
packages, computes SHA-256, signs if SignPath is configured, publishes the release and generates the winget and Scoop manifests).
Everything that needs accounts or secrets is in section 7; none of that is done by the repository code on its own.

## 1. Versioning

[SemVer](https://semver.org/): `0.x.y` while experimental (settings changes may break).
The version must match in **three places**: `version` in `crates/cloakpad-app/tauri.conf.json` (it is the one the
installer and the `.exe` name carry), `crates/cloakpad-app/Cargo.toml` and, in that order, those of `cloakpad-core` and
`cloakpad-cli`. Then `cargo build` to update `Cargo.lock`, commit and tag `vX.Y.Z`.
`release.yml` aborts if the tag does not match `tauri.conf.json`.

## 2. Pre-release checks

```
cargo test --workspace
cargo clippy --workspace
node tools/check-i18n.js
node tools/check-links.js
```

(CI, `.github/workflows/ci.yml`, runs `cargo test` + `cargo build` on Windows and, with node, the i18n check and the
link check on every push and PR.) And by hand, with a real controller: enable, check that the game / "Game Controllers" sees only the virtual one,
disable and check that the real one comes back; force-close the app while it is active and check that it restores on reopening.

## 3. Building the installer

Requirements: stable Rust MSVC and `cargo install tauri-cli --version "^2" --locked` (once). The first time Tauri
downloads NSIS and its plugins (Internet required; they are cached in `%LOCALAPPDATA%\tauri`).

```
cd crates\cloakpad-app
cargo tauri build
```

Result: `target\release\bundle\nsis\Cloakpad_<version>_x64-setup.exe` (about 2.5 MB; the installed `.exe`, about 11 MB).

Verified configuration (actually tested with a silent install and uninstall, see section 4):

| Aspect | Value | Checked |
|---|---|---|
| Scope | `installMode: currentUser`: **no administrator**, in `%LOCALAPPDATA%\Cloakpad` by default | installed with `/S` without UAC |
| WebView2 | `downloadBootstrapper`: if missing, the installer downloads Microsoft's *bootstrapper* and runs it silently | by configuration (WebView2 was already installed: the download could not be observed) |
| Start menu | `Cloakpad.lnk` (Programs root) with the exe icon | yes. Tauri also creates a shortcut on the **Desktop** |
| Icon | the exe's (`icons/icon.ico`) and, since this version, also the installer's own (`installerIcon`) | yes |
| Uninstaller | `uninstall.exe` + entry in "Apps" (name, version 0.1.0, publisher "Cloakpad", icon, path) | yes |
| Languages | selector (es, en, pt-BR, fr, de, it, ja, zh-Hans) | by configuration |
| Contents | only `cloakpad-app.exe` (with the UI embedded) and the uninstaller; **not** the CLI (`cloakpad-cli`, which ships in the portable zip and the Scoop package), scripts, `packaging/` or source code | yes |

Fixed finding: Tauri's uninstaller **left behind `HKCU\Software\Cloakpad\Cloakpad`** (the install folder)
unless "delete application data" was ticked. `crates/cloakpad-app/installer-hooks.nsh` was added
(`installerHooks` in `tauri.conf.json`), which deletes it on uninstall (not on update). The uninstaller does **not** touch
`%APPDATA%\cloakpad` (user settings) or the WebView profile, except with `/DELETEAPPDATA`. The "Cloakpad" value of
`HKCU\...\Run` (start with Windows) is already removed.

> Note: Tauri embeds *everything* in `ui/` into the `.exe`, including `ui/I18N.md` (3 KB of documentation,
> harmless). If that bothers you, move it to `docs/` and update the links.

## 4. Verifying the artifact (testing the installer for real)

Recipe used and repeatable, without touching your real settings:

1. Install silently into a temporary folder (`/D=` goes last and without quotes):
   `Cloakpad_X_x64-setup.exe /S /D=C:\path\to\temp\inst`
   and check `HKCU\...\Uninstall\Cloakpad`, `Cloakpad.lnk` in the Start menu and Desktop, and `HKCU\Software\Cloakpad`.
2. Launch with `APPDATA` pointing to a temporary folder (so neither your settings nor the HidHide state are touched) and
   `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=95xx` to inspect the window over CDP.
   With your own Cloakpad instance open, **a second one does not start** (mutex `Local\CloakpadSingleInstance`) and,
   in addition, it shares the WebView2 profile (`%LOCALAPPDATA%\dev.cloakpad.desktop`, with the chosen language) and fails with
   `0x8007139F` because of differing arguments; to test while it is open you have to use a copy of the exe with the
   identifier and the mutex name changed (same length) — tested that way.
3. Uninstall and check that nothing is left: `uninstall.exe /S _?=C:\path\to\temp\inst` (the `_?=` makes it wait;
   afterwards delete the folder by hand, since it keeps `uninstall.exe`). With the real installation, the uninstaller copies
   `uninstall.exe` to `%TEMP%` and exits right away.
4. Reasonable size (a few MB) and contents: `7z l Cloakpad_..._x64-setup.exe`.

"Install for me" is tested **without running any installer** with `cloakpad-cli install-check hidhide|vigem` (downloads to
a temporary folder, checks signature and hash, shows the result and deletes) and, in the app, with the environment variable
`CLOAKPAD_INSTALL_DRYRUN=1` (does everything except the run step). `cargo test` covers the parsing of the releases JSON, the
closed list of URLs, the rejection of an invalid signature with a genuinely unsigned executable, and the limits.

## 5. Checksum

`release.yml` generates `SHA256SUMS.txt` (format `hash␣␣name`, lowercase) and publishes it with the release. By hand:

```
Get-FileHash .\target\release\bundle\nsis\Cloakpad_*_x64-setup.exe -Algorithm SHA256
```

## 6. Automation: CI and release

* `.github/workflows/ci.yml`: on every push to `main` and on every PR, on Windows `cargo test --workspace` +
  `cargo build --release -p cloakpad-cli -p cloakpad-app`; `node tools/check-i18n.js` (loads `core.js`, the eight
  languages, `install.js`, `control.js`, `gyro2.js` and `library.js` as `index.html` does, runs `I18N.selfTest()` and checks the Rust
  messages against `en.js`); and `node tools/check-links.js` (relative links in every `.md` file and `llms.txt`).
* `.github/workflows/release.yml`: when a `v*` tag is pushed: checks that the tag matches the version, runs
  the tests, builds the CLI, installs `tauri-cli`, runs `cargo tauri build` (NSIS), assembles the portable zip
  (`Cloakpad-portable-x64-<ver>.zip` with app + CLI + licenses), **signs with SignPath only if the secret
  `SIGNPATH_API_TOKEN` exists**, computes `SHA256SUMS.txt`, publishes the release (a normal release; only tags with a `-` such as `v0.2.0-rc1` are marked *pre-release*, with
  auto-generated notes) and uploads the filled-in winget and Scoop manifests as a workflow artifact
  (`tools/render-manifests.ps1`).
* Templates: `packaging/winget/` (the 3 YAML files for 0.1.0 with `<INSTALLER_SHA256>`) and `packaging/scoop/cloakpad.json`
  (with `<PORTABLE_SHA256>`). To fill them in by hand:
  `pwsh tools/render-manifests.ps1 -Version 0.1.0 -Dist <folder with the artifacts> -Out <output>`.

## 7. Which accounts and secrets are needed (steps for you)

Status: the `Braveras/scoop-bucket` repository exists and the winget PR is open (section below). Code signing is not set up. The repository code does not request signatures, submit to winget or create releases on its own.

**Publishing a release (GitHub account only, no secrets)**

1. `git tag vX.Y.Z && git push origin main --tags` (with the version already bumped in `tauri.conf.json`).
2. Watch the *Actions* tab → "Release". When it finishes, the release appears with the installer, the zip and `SHA256SUMS.txt`.
   (`GITHUB_TOKEN` is provided by Actions itself; the workflow requests `contents: write`.)

**Free code signing with SignPath Foundation (optional, recommended)**

1. Apply to the open-source program at <https://signpath.org/foundation> (application form; they require a project
   with an OSI license —MIT/Apache-2.0 qualifies—, a public, published and maintained repository). Check
   the current requirements: they usually demand a visible **code signing policy** and a privacy statement
   in the README (the README's privacy snippet already describes the app's only connection).
2. If accepted: in SignPath create an organization/project (slug `cloakpad`), an *artifact configuration* for a
   single `.exe` (the NSIS installer) and a *signing policy* (`release-signing`), and connect "GitHub.com" as a trusted
   build system (install its GitHub App on the repository).
3. In GitHub → Settings → Secrets and variables → Actions: **secret** `SIGNPATH_API_TOKEN` (API token of a SignPath
   CI user) and **variables** `SIGNPATH_ORGANIZATION_ID`, and, if your slugs differ, `SIGNPATH_PROJECT_SLUG` and
   `SIGNPATH_SIGNING_POLICY_SLUG`.
4. The next tag will sign by itself: the workflow uploads the unsigned installer, waits for the signature, checks
   `Get-AuthenticodeSignature` = `Valid` and publishes the signed one (SHA-256 values are computed *after* signing).
   Without the secret those steps are skipped and the release is published unsigned, as so far.
5. Honest limits: with SignPath Foundation the publisher Windows will show is "SignPath Foundation", not your name; only the
   installer is signed (not the `cloakpad-app.exe` inside: signing it too would require two build passes); and
   SmartScreen reputation is built with downloads (OV signing removes the "unknown publisher" warning, not
   necessarily the "not commonly downloaded" one).

**winget** (GitHub account; each version is a PR to `microsoft/winget-pkgs`). Status: the first PR for 0.1.0 is open and
under review ([#499353](https://github.com/microsoft/winget-pkgs/pull/499353)); the package is not installable yet.

1. Download the `manifests` artifact from the release workflow (or run `tools/render-manifests.ps1`).
2. Validate and test: `winget validate --manifest <folder>`; in Windows Sandbox `winget settings --enable
   LocalManifestFiles` and `winget install --manifest <folder>`.
3. First time: *fork* `microsoft/winget-pkgs`, copy the 3 YAML files to `manifests/b/Braveras/Cloakpad/<version>/` and open the
   PR (or `wingetcreate submit <folder>`; `wingetcreate token --store` stores a GitHub PAT with `public_repo` permission).
   The PackageIdentifier `Braveras.Cloakpad` and the publisher "Braveras" are an assumption based on the GitHub username:
   change them beforehand if you prefer another.
4. Later versions: `wingetcreate update Braveras.Cloakpad --version X.Y.Z --urls <setup URL> --submit`.
   An unsigned installer may pass validation but Microsoft Defender SmartScreen may flag it.

**Scoop** (no separate account; a bucket repository is needed)

1. The `Braveras/scoop-bucket` repository **already exists** with `bucket/cloakpad.json` for 0.1.0. For a new version, copy the filled-in JSON over it and push (or let the bucket's autoupdate workflow do it).
2. Users: `scoop bucket add braveras https://github.com/Braveras/scoop-bucket` and `scoop install cloakpad`
   (installs the portable zip, creates the shortcut and exposes `cloakpad-cli`). `checkver`/`autoupdate` are already in the JSON
   (Scoop's bucket template ships the workflow that updates it automatically). `checkver` reads the releases list
   (`$[0].tag_name`) rather than `"github"`, because the `github` shorthand uses the *latest release* API, which ignores
   pre-releases (every `v0.x` is one). Getting into the official *Extras* bucket requires
   meeting its popularity criteria: later.

## 8. Code signing and SmartScreen

Until SignPath is requested, the installer is **not signed**. Consequence: Windows SmartScreen will show "Windows
protected your PC / unknown publisher" and the user must click *More info → Run anyway*; some
antivirus products may give false positives (Cloakpad reads controllers, lists processes and touches a filter driver: that sounds suspicious
to a heuristic). Mitigations, from least to most costly:

1. **Unsigned + transparency:** publish the checksum, open source code and explain the warning in the README. Free.
2. **SignPath Foundation (free for OSS):** section 7; already integrated in `release.yml`.
3. **Azure Trusted Signing (Artifact Signing):** Microsoft's managed signing, low monthly fee; identity
   verification; SmartScreen reputation builds faster. Availability by country/entity: check current status.
4. **OV or EV code signing certificate** from a commercial authority (annual fee). Since 2023 keys must be
   on hardware/HSM. EV gives almost immediate SmartScreen reputation; OV gains it with downloads.
5. Submit the installer to Microsoft Defender ("Submit a file") to correct false positives.

To sign with Tauri without SignPath: `bundle.windows.signCommand` (or `certificateThumbprint`) in `tauri.conf.json`; do not store
certificates or passwords in the repository (use CI secrets).

## 9. "Install for me": HidHide and ViGEmBus (licenses and decision)

The wizard has one button per component (`cloakpad-core/src/install.rs`). It is the **app's only network connection** and
only happens when it is pressed: `curl.exe` from System32 requests `api.github.com/repos/nefarius/{HidHide,ViGEmBus}/releases/latest`
and the `.exe` from `github.com/nefarius/<repo>/releases/download/…` (following, each checked against the list,
the redirects to `objects.githubusercontent.com` / `release-assets.githubusercontent.com`); maximum size 32 MB, limits of
20 s (API) and 180 s (download), its own temporary folder that is deleted when done. Before running anything: Authenticode signature
`Valid` **and** publisher `Nefarius Software Solutions e.U.` (checked with the real installers HidHide 1.5.230 and
ViGEmBus 1.22.0: signed by DigiCert with a timestamp) and, if the API reports a `digest`, the SHA-256; while it is
being checked and run, the file stays open without write permission (nobody can change it between the check and
the use). It is then run with UAC elevation (`Start-Process -Verb RunAs`, the Windows prompt shows the signed
publisher) with `/exenoui /quiet /norestart` (both are *Advanced Installer* installers wrapping an MSI; the
switches come from the binaries themselves), the exit codes are interpreted (0 good; 3010/1641 restart; 1223 UAC
cancelled; 1602 cancelled; 1618 another installation in progress) and the component is checked again to see that it responds.

**Licenses** (consulted in the official repositories, 2026-12-07):

| Component | License | Status |
|---|---|---|
| HidHide | MIT (© Eric Korff de Gidts 2020; © Benjamin Höglinger-Stelzer 2021–2024) | active |
| ViGEmBus | BSD-3-Clause (© 2016–2020 Nefarius Software Solutions e.U.) | **archived** since Nov. 2023; still downloadable |

**Decision: download when the button is pressed, do not bundle.** Although both licenses would allow redistribution (MIT: keep
the notice; BSD-3: keep notice/conditions and do not use the author's name to promote), bundling:
(1) would force us to include notices and track versions (HidHide gets updated; ViGEmBus stayed fixed) and to re-publish
our installer for each; (2) would inflate the installer (about 14 MB more) and mix two kernel drivers with our
`.exe`, which **worsens** the antivirus/SmartScreen false positives that are already a concern; (3) would make Cloakpad
responsible for distributing a third-party driver. Downloading the official installer signed by its author preserves the original chain of
trust and keeps Cloakpad's installer small and unprivileged. Trade-off: Internet is needed
for "Install for me"; without it, the "Download" button (browser) and manual installation remain available. If one day
ViGEmBus disappeared from GitHub, its last signed installer would have to be bundled (BSD-3 allows it) — this module's
signature check would work just the same.

## 10. Publishing by hand (plan B)

If the workflow fails: build (section 3), compute the hash (section 5), create the release on GitHub with the tag,
attach the installer and `SHA256SUMS.txt`, paste the changelog and the hash.
**License**: decided, MIT or Apache-2.0 (see `LICENSE-MIT` and `LICENSE-APACHE`).
There is no automatic update: users download the new version and install over it (settings in
`%APPDATA%\cloakpad` are kept).
