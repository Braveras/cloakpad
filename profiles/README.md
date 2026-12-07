# Cloakpad profile library

Every `*.json` file in this folder is one entry of the **profile library**: a ready-made per-game (or generic)
profile that Cloakpad users can add with one click from *Settings > Profiles > Library*.

The files are compiled into the executable (`crates/cloakpad-core/build.rs` + `include_str!`), so the app never reads
files from here at run time and never uses the network for the library. Adding a profile is therefore a pull
request: **`cargo test` validates every file in this folder**, and a malformed entry fails the tests (and any CI that runs `cargo test`).

## Honesty rules

* `verified: true` means someone really tried the profile with a real controller and a real game. `notes` must say
  **what** was tested and **with which controller** (for example "Played the first two hours of X with a Switch Pro
  over USB; the right stick dead zone removed the drift I had").
* Anything else is `verified: false` and its `notes` must contain the word **untested** ("Untested template. ...").
  The validator enforces this in both directions.
* Do not invent per-game values you cannot justify. A generic template with sensible defaults is better than a
  made-up "perfect settings for X".

## File format

One JSON object per file, named `<id>.json`. Unknown fields are rejected.

| Field | Type | Required | Meaning |
|---|---|---|---|
| `schema` | number | yes | Schema version. Currently `1`. |
| `id` | string | yes | Stable id, also the file name. Lowercase letters, digits and single hyphens, max 48 characters. Never change it once published. |
| `name` | string | yes | Game or app name shown to the user (max 80). |
| `description` | string | yes | What the profile does and why (max 400). English. |
| `match` | string[] | no | Process names (`.exe`, **lowercase**, no path; max 12). Empty or missing = generic template: the user picks the process when adding it. A process may appear in only one entry. |
| `author` | string | yes | Your name or GitHub username (max 60). |
| `tags` | string[] | no | Up to 8 lowercase tags (`a-z`, digits, hyphens). Used for filtering. |
| `verified` | bool | yes | See *Honesty rules*. |
| `notes` | string | yes | What was tested and with which controller, or "Untested template. ..." (max 600). |
| `output` | string | no | Suggested output: `"xbox360"` or `"ds4"`. Same field as `Profile.output` in `settings.json`. |
| `passthrough` | bool | no | "Use the controller directly": while the game runs, Cloak stays off (native Switch Pro gyroscope and HD rumble). Same field as `Profile.passthrough`. Needs `match`; cannot be combined with `output` or `tuning`. |
| `tuning` | object | no | Button, stick and gyroscope settings. **Exactly** the `Tuning` object of `settings.json` (see below). |

An entry must change something: `tuning`, `output` or `passthrough: true`.

### `tuning`

It is the same serialization Cloakpad writes in `settings.json` and in "Export" (`Tuning` in
`crates/cloakpad-core/src/settings.rs`). You may omit any field: missing fields take their default. Unknown fields and
out-of-range values are rejected (dead zones 0-30, outer dead zones 0-20, `turbo_hz` 1-30, gyro `sensitivity` 0.1-10,
`gyro.deadzone` 0-20, `gyro.smoothing` 0-100, `gyro.limit` 10-100, valid button names...). The easiest way to get a
correct object is to configure a profile in the app and use **Share** on it (see below).

```json
{
  "schema": 1,
  "id": "template-precise-aiming",
  "name": "Precise aiming",
  "description": "Radial dead zone on both sticks and a soft response curve on the right stick...",
  "match": [],
  "author": "cloakpad",
  "tags": ["template", "shooter", "aiming"],
  "verified": false,
  "notes": "Untested template. Values are a conservative starting point...",
  "tuning": { "deadzone_left": 8, "deadzone_right": 8, "curve_right": "soft" }
}
```

## How to contribute a profile

1. In Cloakpad, add the game under *Profiles*, tune its settings (sticks, buttons, gyroscope) and play with it.
2. Press **Share** on the profile. The preview shows exactly what would be shared (game, process, settings: no paths, no
   device serials, no user or computer name). Choose **Copy as text**, **Save as file…**, or **Open prefilled GitHub issue**
   (the *New profile for the library* form with the fields already filled in; if the entry is too long for a link it is
   copied to the clipboard and the form opens blank). Cloakpad itself sends nothing. From a terminal:
   `cloakpad-cli --json profiles export <id>` prints the same entry.
3. Save it as `profiles/<id>.json` in your fork (the `id` is already in the file; the file name must match).
4. Replace the three `TODO` placeholders: `description`, `author` and `notes`. The validator rejects any text that still
   contains `TODO`, so a half-filled entry cannot be merged by accident.
5. Check the process name in Task Manager (Details tab) and write it in lowercase in `match`. If you are not sure it is
   right, say so in `notes`.
6. Set `verified` to `true` **only** if you tested it, and then describe what and with which controller in `notes`. If
   not, leave `verified: false` and keep the word "untested".
7. Run `cargo test -p cloakpad-core library` and open a pull request (the template has a checklist). You can also open
   an issue with the "New library profile" form if you cannot make a PR.

## Importing a shared profile

Anyone can add a profile somebody shared with them (a library-entry JSON, even one still carrying the `TODO` texts):
in the app, **Import shared profile** (paste the text or open the file; it is checked and summarised before anything is
added), or `cloakpad-cli profiles import <file|-> [--exe <name.exe>] [--replace]` with Cloakpad closed. The import is
deliberately narrow: at most 64 KB, unknown fields rejected at every level (so it cannot carry local control, update
or any other setting), the same checks on processes, output and `tuning` ranges as the library, a new profile id
every time, and an existing profile for the same process is only replaced if you say so. A generic template (empty
`match`) needs you to name the process (`--exe` in the CLI).

## Validation

`cargo test --workspace` runs `library::tests::all_library_profiles_are_valid`, which loads **every**
`profiles/*.json`, and fails with the file name and the reason if one does not parse, has unknown fields or
out-of-range values, has an invalid or duplicated process name or id, or has a file name different from `<id>.json`.

## What the app does with an entry

* **Add**: creates a new profile in the user's settings with a new id. Existing profiles are never overwritten
  silently: if the user already has a profile for that process, the app asks whether to replace it.
* **Suggestion**: while the app window is visible, if a running process matches an entry's `match` and the user has no
  profile for it, a dismissible notice offers to add it ("Add / Not now / Don't ask again").
