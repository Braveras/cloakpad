# Security

Cloakpad is a Windows desktop application that **makes no network requests**, but it interacts with two drivers
(HidHide and ViGEmBus) and modifies HidHide's list of hidden devices, so a bug could leave a controller hidden or
allow that list to be abused.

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
