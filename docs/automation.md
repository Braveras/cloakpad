# Automation and AI integration

Cloakpad can be driven by scripts and AI agents without the UI, with three layers that build on each other:

1. **CLI with `--json`**: queries and one-shot actions, stable output and exit codes.
2. **Local control channel**: a JSON Lines protocol over a Windows named pipe, served by the app (opt-in) or by
   `cloakpad-cli daemon` (headless).
3. **MCP server** (`cloakpad-cli mcp`): the same operations as Model Context Protocol tools for Claude and other agents.

Everything is local. There is no network listener anywhere; the only network uses Cloakpad makes are the
opt-in "Install for me" button, the WebView2 bootstrapper (installer only, if missing) and the optional update check, off by
default (see [PRIVACY](PRIVACY.md) and [CONTRIBUTING](../CONTRIBUTING.md)). The "Update" button of the update notice (download + hash-verified silent install) exists only in the app UI: it is not a control command, not in the CLI and not in the MCP server, and the whitelist must not gain it.

## 1. CLI (`--json`)

`--json` can go anywhere on the command line. It makes the command print **exactly one JSON line** on stdout:

```json
{"ok":true,"data":{ ... }}
{"ok":false,"error":{"code":"not_found","message":"...","exit_code":3}}
```

Errors are also printed on stdout in `--json` mode so a script reads a single stream. Without `--json`, results are
human text and errors go to stderr. Keys are sorted alphabetically (stable output).

`--yes` / `-y` (or simply running without a TTY, or with `--json`) guarantees that no command waits for the keyboard.
`gyro-test` switches to its automatic mode in that case.

| Command | What it does | Needs a running instance? |
|---|---|---|
| `status` | Cloak on/off, output, controller, HidHide/ViGEmBus availability. Offline: `{"running":false,...}` | no (answers offline) |
| `list` | Physical controllers detected (HID) | no |
| `pad-info` | Raw HID game devices (`--json`: no `--probe`) | no |
| `diag` | Diagnostics. Full with an instance; partial offline (`"partial":true`) | no (partial offline) |
| `profiles list` | Per-game profiles (live from an instance, else `settings.json`, read-only) | no |
| `profiles export <id>` | One profile as a library-entry JSON with personal data removed, plus a prefilled `new_profile` issue URL (`--json`: `entry`, `json`, `file_name`, `issue_url`, `issue_has_entry`). Reads `settings.json`; sends nothing. Exit 3 unknown id, 2 if the profile has nothing of its own to share | no |
| `profiles import <file\|-> [--exe <name.exe>]... [--replace]` | Adds a shared profile (library-entry JSON, max 64 KB, validated, new id, never touches local control/updates) to `settings.json`. Exit 2 invalid input or generic template without `--exe`, 1 `conflict` (use `--replace`), 5 if Cloakpad is running (use the app's **Import shared profile**) | needs the instance lock |
| `library list` / `library search <text> [--verified]` / `library show <id>` | Built-in profile library | no |
| `schema <settings\|profile\|library-entry\|control>` | Prints the bare JSON Schema (compact with `--json`) | no |
| `hh-status` / `install-check <hidhide\|vigem>` | HidHide report; dry-run installer check (downloads, verifies, never installs) | no |
| `update-check` | Explicit network command: asks GitHub for the newest release and compares it with this build. Read-only (the app's Update button is not available here), stores nothing, works whatever the app's setting says. `--json` data: `current`, `latest` (`null` if no release), `update_available`, `prerelease`, `url` (release page, `null` unless newer); errors: `network`, `timeout`, `too_big`, `parse`, `unsupported` (exit 1) | no |
| `hh-restore` | Restore the HidHide lists from Cloakpad's backup | needs the instance lock |
| `ctl <command> [json-object \| key=value ...]` | Any whitelisted control command against a running instance | yes |
| `daemon [--simulate] [--seconds N]` | Headless engine + control pipe | (is the instance) |
| `mcp` | MCP server on stdio | optional |
| `run`, `read`, `imu`, `gyro-test`, `gyro-analyze`, `selftest` | Interactive tools and hardware tests | no |

`ctl` takes either one JSON object or `key=value` pairs; values that parse as JSON (`true`, `3`, `["a.exe"]`) are taken
as such. In PowerShell 5.1 inline JSON loses its quotes, so prefer the pairs form:
`cloakpad-cli ctl set_enabled enabled=true`.

Every `--json` result carries `"source":"instance"` (answered by a running Cloakpad) or `"source":"offline"`.

### Exit codes

| Code | Meaning | `error.code` examples |
|---|---|---|
| 0 | OK | |
| 1 | Generic error | `failed`, `timeout`, `io`, `engine_crashed` |
| 2 | Usage: unknown command or bad/missing argument | `usage`, `unknown_command`, `invalid_args`, `bad_request`, `too_large` |
| 3 | Not found: no controller, unknown library entry, unknown profile | `not_found` |
| 4 | Access or security: the pipe belongs to, or is served by, another user | `access_denied`, `untrusted_server` |
| 5 | Busy: another Cloakpad holds the exclusive lock (app or daemon), or the control channel is full | `busy` |
| 6 | No running instance reachable (not running, or local control is off) | `unavailable` |

The codes never change meaning. (Before this feature, "already running" used exit code 3; it is now 5.)

## 2. Local control channel

### Switching it on

* **App**: Settings > Expert > *Allow local control (CLI/MCP)*. Off by default and persisted as `control.enabled` in
  `settings.json`. It can not be turned on through the pipe, through "Import settings" or by a shared profile.
* **Daemon**: `cloakpad-cli daemon` opens it by definition. It runs the same `Engine` as the app, takes the same
  exclusive instance lock (so the app and the daemon can not run together) and stops on Ctrl+C. Stopping turns Cloak
  off and restores the HidHide lists; a hard kill is covered by the same crash recovery as the app (the backup is
  restored at the next start). `daemon --simulate` serves a fake in-memory controller instead of the engine (no
  HidHide, no ViGEmBus, no hardware): use it to test integrations safely; `status.host` is `"simulated"`.

### Transport and protocol

Pipe: `\\.\pipe\cloakpad-control-<Windows user name>` (override the id with the `CLOAKPAD_CONTROL_ID` environment variable,
used by the tests). One JSON object per line, UTF-8, `\n`:

```
-> {"id":1,"cmd":"set_enabled","args":{"enabled":true}}
<- {"id":1,"ok":true,"result":{"requested":true,"settled":true,"status":{...}}}
<- {"id":2,"ok":false,"error":{"code":"invalid_args","message":"unknown argument `x`"}}
```

`id` (number, string or null) is echoed back; `args` is optional. Schema: `cloakpad-cli schema control` /
[docs/schema/control.json](schema/control.json).

| Command | Arguments | Result |
|---|---|---|
| `status` | none | `host`, `version`, `cloak{enabled,requested,by_profile,profile,paused_by,physical_hidden,virtual_connected,xinput_slot}`, `output{id,name}`, `controller`, `components{hider,virtual_pad}`, `crashed`, `recovery`, `message` (free text for people, do not parse) |
| `list_pads` | none | `controllers[]` `{id,name,vid_pid,family,verified,has_motion,bus}`, `in_use` |
| `set_enabled` | `enabled: bool` | `requested`, `settled`, `status`. Same flow as the main button |
| `set_output` | `output: "xbox360"\|"ds4"` | `output`, `status` |
| `select_device` | `id: string\|null` (from `list_pads`; null = automatic) | `selected`, `automatic` |
| `list_profiles` | none | `global_output`, `profiles[]` |
| `library_search` | `query?`, `verified_only?`, `limit?` (1-50) | `entries[]`, `count` |
| `library_import` | `id`, `exes?` (process names), `replace?` | `status`: `done` \| `conflicts` \| `needs_exe` \| `bad_exe` |
| `diagnose` | none | `checks[]` `{level,title,detail}`, `errors`, `warnings`, `ok` |
| `restore_controller` | none | `restored`, `message`. Turns Cloak off and restores HidHide from the backup |
| `create_report` | `include_processes?` | `text`: the redacted support report |

Protocol errors: `bad_request`, `unknown_command`, `invalid_args`, `not_found`, `failed`, `too_large`, `busy`,
`engine_crashed`.

### Security model

This channel lets a program change what your games see, so it is deliberately narrow:

* **Off unless you ask**: the app does not open the pipe until you switch it on. The explanation next to the switch
  says that any program running as your Windows user can control Cloakpad while it is on.
* **Only the current user**: the pipe is created with an explicit protected DACL, `D:P(A;;GA;;;<your SID>)`. The default
  DACL of a pipe lets Everyone read it; that is not used. Remote clients are rejected (`PIPE_REJECT_REMOTE_CLIENTS`),
  and the server refuses to start if the name is already taken (`FILE_FLAG_FIRST_PIPE_INSTANCE`). A unit test reads the
  DACL back from a live pipe. The client connects with `SECURITY_IDENTIFICATION` and refuses a server that provably
  runs as another user.
* **What it can not do**: the command list is a closed whitelist (table above); unknown commands and unknown arguments
  are rejected. There are no file paths and no program execution. `library_import` only takes library ids and process
  *names* (paths are reduced to a file name). The channel can not change `control.enabled`.
* **Limits**: requests over 64 KiB are refused, at most 4 simultaneous connections (the others get `busy`), idle
  connections are closed after 120 s.
* **Audit**: every command is written to the application log (`%APPDATA%\cloakpad\logs`); read-only polling is
  rate-limited to one line per command every 10 s.
* **Same guarantees as the button**: `set_enabled(true)` goes through the same engine path as the UI button, so the
  guaranteed restoration (guard objects, shutdown on exit, restore-at-next-start after a crash) applies unchanged.
  `restore_controller` is the same as "Restore my controller".
* `create_report` returns the same redacted text as the in-app report. It can include the last log lines: treat it as
  private. Nothing is ever sent anywhere by Cloakpad.

Out of scope: a malicious program already running as your user can drive the pipe while it is on (it could equally
inject input). Keep it off when you do not use it.

## 3. MCP server

`cloakpad-cli mcp` speaks JSON-RPC 2.0 over stdio, hand-written on `serde_json` (no SDK, no async runtime). It supports
the current revision of the protocol (**2026-07-28**: stateless, `server/discover`, per-request `_meta`) and the
handshake revisions (`initialize` with 2025-11-25 and 2025-06-18). Every stdout line is a valid JSON-RPC message; logging
goes to stderr. The server exits when stdin closes.

It connects to the control pipe of a running instance (app with local control on, or daemon). Tools that do not need the
engine also work with nothing running.

### Registering it

Claude Code:

```
claude mcp add cloakpad -- cloakpad-cli.exe mcp
```

Use the full path if `cloakpad-cli.exe` is not on `PATH` (the Scoop package puts it there):

```
claude mcp add cloakpad -- "C:/Tools/Cloakpad/cloakpad-cli.exe" mcp
```

Claude Desktop (`%APPDATA%\Claude\claude_desktop_config.json`):

```json
{
  "mcpServers": {
    "cloakpad": {
      "command": "C:\\Tools\\Cloakpad\\cloakpad-cli.exe",
      "args": ["mcp"]
    }
  }
}
```

Any other MCP client: command `cloakpad-cli.exe`, arguments `mcp`, transport stdio.

### Tools

| Tool | Control command | Needs an instance | Hints |
|---|---|---|---|
| `cloakpad_status` | `status` | no (offline: `running:false`) | read-only |
| `cloakpad_list_controllers` | `list_pads` | no | read-only |
| `cloakpad_enable` (`output?`) | `set_output` + `set_enabled` | yes | not destructive, idempotent |
| `cloakpad_disable` | `set_enabled` | yes | not destructive, idempotent |
| `cloakpad_list_profiles` | `list_profiles` | no (reads `settings.json`) | read-only |
| `cloakpad_library_search` (`query`, `verified_only`, `limit`) | `library_search` | no | read-only |
| `cloakpad_library_import` (`id`, `exes`, `replace`) | `library_import` | yes | destructive (`replace` overwrites) |
| `cloakpad_diagnose` | `diagnose` | no (partial) | read-only |
| `cloakpad_restore_controller` | `restore_controller` | yes | destructive (interrupts the virtual pad) |
| `cloakpad_generate_report` (`include_processes`) | `create_report` | yes | read-only |
| `cloakpad_get_schema` (`name`) | none | no | read-only |

Results are returned as `structuredContent` (JSON) plus the same JSON as text. Failures are tool results with
`isError: true` and a text starting with the error code; "no instance" errors tell the model how to start one. The
server's `instructions` ask the model to confirm with the user before turning Cloak on or off while a game is open.

## 4. JSON Schemas

`docs/schema/` holds `settings.json`, `profile.json`, `library-entry.json` (generated from the Rust types with `schemars`,
so they can not drift: a test compares them) and `control.json` (hand-written). `cloakpad-cli schema <name>` prints them.
After changing a type, regenerate with `UPDATE_SCHEMAS=1 cargo test -p cloakpad-cli --test schemas`. The same tests
validate every `profiles/*.json`, default settings and every protocol message against the schemas. (Per-field `description` annotations are
deliberately stripped from the generated schemas to keep them compact; the field meanings are documented in this file and in
the doc comments of the Rust types, which are in English.)

## 5. Testing without touching your controller

* `cargo test --workspace` covers the protocol in memory, the real named pipe (including its DACL) with a simulated
  backend, the MCP server, exit codes and schemas. None of it touches HidHide, ViGEmBus or a controller.
* `cloakpad-cli daemon --simulate` plus `cloakpad-cli mcp` lets an agent exercise `cloakpad_enable` safely
  (`CLOAKPAD_CONTROL_ID=sandbox` keeps it away from a real instance).
