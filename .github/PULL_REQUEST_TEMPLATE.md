## What changes and why

<!-- Describe the change in a few lines. -->

## How it was tested

- [ ] `cargo test --workspace`
- [ ] `cargo clippy --workspace` with no new warnings
- [ ] Tested by hand on Windows (say with which controller, or "no hardware")

## Checklist

- [ ] If I touch UI text: keys added to **all 8** languages (`ui/i18n`) and `I18N.selfTest()` returns `ok`
- [ ] If I change a Rust message: its `m.*`/`d.*` key updated in every language
- [ ] If I add a controller: it is marked experimental until tested with real hardware
- [ ] No telemetry or network requests added
- [ ] Documentation updated where relevant
- [ ] If I add or change a profile in `profiles/`: `cargo test -p cloakpad-core library` passes, `verified: true` only if I really tested it (and `notes` says what and with which controller), `match` is lowercase and checked in Task Manager
