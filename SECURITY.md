# Security

## What the suite is, and what that implies

`vn-core` is the shared foundation of four local-first desktop applications. The data they
handle is personal by construction: tax records, a document library, the startup entries
and scanning results of the machine they run on. The security posture follows from that:

- **No telemetry. No analytics. No crash reporting.**
- **No network in the foundation.** `vn-core`, `vn-platform`, `vn-ui`, `vn-ui-test` and
  `vn-shell` contain no socket. `vn-net` is a separate, opt-in crate; the reference
  application does not depend on it, and `cargo xtask audit` proves it from the graph.
- **No `unsafe`.** `unsafe_code = "forbid"` in every crate, plus a textual audit.
- **No cloud.** A user's data folder is the only place a user's data is written.

## The guarantees this repository implements

| Area | Guarantee | Where |
| --- | --- | --- |
| Files | Every write is a temp file, `sync_all`, rename, directory sync; a failed replace retries on Windows and never truncates the old value | `vn-platform::store` |
| Corrupt state | A bad settings file is reported and replaced by defaults; the window still opens | `Load`, `JsonFile` |
| One window | An advisory lock released by the OS even after a kill; a second launch wakes the first instead of writing beside it | `vn-platform::instance` |
| Paths | An environment override must be absolute; a writable probe replaces an unusable folder and says so | `vn-platform::paths` |
| External URLs | Scheme allow-list (`http`, `https`, `mailto`), refusal of shell metacharacters and whitespace, 2048-character cap | `vn-platform::open` |
| Processes | Children own a process group; a cancel kills the group, not just the first process | `vn-platform::runner` |
| Downloads (in `vn-net`) | 10 s connect / 25 s global timeout, platform certificate store, byte cap enforced while reading | `vn-net::http` |
| Hashing | Streaming, bounded by a size cap; the cache cannot report a stale digest as current | `vn-platform::hash` |

## What this repository does not do

It does not sandbox an application, encrypt a data folder, verify a signature, or decide
what a downstream application is allowed to delete. Those are the applications' decisions,
and each one documents its own threat model. `vn-core` provides the safe primitives; it
does not claim that an application built on it is safe by itself.

## Reporting a problem

Open a private security advisory on the repository
(`https://github.com/vecnode/vn-core/security/advisories/new`) rather than a public issue.
Include the version (a tag), the platform, and the smallest reproduction you can.

Please do not include personal data — a real tax record, a document, a scan of a real
machine — in a report. A synthetic file that reproduces the behaviour is enough.

## Supported versions

The latest release tag on `main`. Fixes land on `dev`, are released as a new tag, and are
named in `CHANGELOG.md`.
