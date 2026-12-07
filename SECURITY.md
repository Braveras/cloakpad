# Security

Cloakpad is a Windows desktop application that **makes no network requests except the opt-in "Install for me"
download, the WebView2 bootstrapper (installer only, if WebView2 is missing) and the optional update check (off by
default; it reads the public GitHub releases list and, only after you click *Update* in the banner, downloads the installer,
verifies its SHA-256 against the release's `SHA256SUMS.txt` and runs it)** (see
[docs/PRIVACY.md](docs/PRIVACY.md)), but it interacts with two drivers (HidHide and ViGEmBus) and
modifies HidHide's list of hidden devices, so a bug could leave a controller hidden or allow that list to be abused.

Also in scope: the **local control pipe** (a Windows named pipe, **off by default**, restricted to the current user, used by
`cloakpad-cli` and the MCP server; see [docs/automation.md](docs/automation.md)). It has no network listener, but a flaw
that let another user, a remote client or a process without the right to do so drive Cloakpad through it is a vulnerability.

## Supported versions

Only the latest published version. The project is in the 0.x phase.

## How to report a vulnerability

**Do not open a public issue.** Use the repository's GitHub private vulnerability reporting
(*Security → Report a vulnerability*) or contact the maintainer through the channel listed on the repository profile.
Include the version, steps to reproduce and impact. We will respond as soon as possible (this is a personal project: no
guaranteed timelines). Please do not disclose it until a fix is available.

## Out of scope

Vulnerabilities in HidHide, ViGEmBus (archived since November 2023) or Windows: report them to those projects. An unsigned
installer flagged by SmartScreen is not a vulnerability (see [docs/RELEASE.md](docs/RELEASE.md)).
