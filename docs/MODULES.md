# Modules: what lives here, what should, and what must not

This page answers the question "the applications in the suite already do X — does the core
have it, and should it?". The survey behind it is in [`PLAN.md`](PLAN.md); the rule that
decides every row is the same:

> A module moves into the core when **two** downstream applications need it, and its
> interface can be stated without naming a domain type. One application's need stays in
> that application.

Status values: **here** (implemented and tested in this repository), **next** (the
interface is clear and at least two applications need it; not yet built), **downstream**
(it is a product decision, not a primitive).

## Implemented

| Area | Downstream source | What the core now provides | Crate |
| --- | --- | --- | --- |
| Civil dates, ISO strings | `vnp-core/time.rs`, `vnf-core/dates.rs`, `vnl-core/time.rs` | `time`: Hinnant date arithmetic, ISO formatting, no clock | `vn-core` |
| Human sizes | `vnp-core/system.rs`, `vnr` report formatting | `bytes`: binary units and bounded percentages | `vn-core` |
| Settings that may be corrupt | `vnp-core/state.rs`, `vnf-store/settings.rs` | `load`: `Load<T>` with missing / loaded / invalid-and-defaults | `vn-core` |
| Background job identity | `vnp-core/state.rs`, `vnr` scan messages | `job`: `JobId`, `JobOutcome`, `Progress`, `JobRow` | `vn-core` |
| Notices | `vnp-core/state.rs`, `vnf` status string | `notice`: one sentence and one tone | `vn-core` |
| Child-process output | `vnp-core/output.rs` | `output`: classify, strip ANSI, split chunks | `vn-core` |
| File-event quiet periods | `vnr-core/watch.rs` | `debounce` | `vn-core` |
| Scheduled intervals | `vnr-core/schedule.rs` | `schedule`: seeded jitter, sleep detection | `vn-core` |
| Platform/asset data | `vnl-core/platform.rs` | `target`: `Os`, `Arch`, `Target`, asset matching | `vn-core` |
| Release tags | `vnl-core/version.rs` | `version`: parse and order, pre-releases included | `vn-core` |
| Per-user folders | `vnf-store/location.rs`, `vnr-native/paths.rs`, `vnp-host/paths.rs` | `paths`: one policy, writable fallback, note | `vn-platform` |
| Atomic JSON files | `vnf-store/atomic.rs`, `vnr-native/store.rs`, `vnp-host/store.rs` | `store::JsonFile`, `write_atomic` | `vn-platform` |
| One window per folder | `vnr-native/instance.rs`, `vnp-host/instance.rs` | `instance`: lock, wake, stop, pid | `vn-platform` |
| Running a process | `vnp-host/runner.rs`, `vnr-native/scan.rs` | `runner`: process groups, streamed lines, cancel | `vn-platform` |
| Opening a URL or a file | `vnp-host/browser.rs`, `vnl-native/launch.rs` | `open`: scheme allow-list, path open, reveal | `vn-platform` |
| Hashing | `vnr-native/hash.rs` | `hash`: streaming SHA-256, size cap, mtime cache | `vn-platform` |
| Logging | ad hoc in four applications | `log`: env filter, timestamp, file under the data folder | `vn-platform` |
| HTTP with the OS trust store | `vnl-native/http.rs`, `vnp-host/ollama.rs` | `http`: bounded `GET`/`POST`, platform verifier | `vn-net` |
| API response cache | `vnl-native/cache.rs` | `cache`: TTL JSON cache | `vn-net` |
| GitHub releases | `vnl-native/feed.rs`, `vnp-host/github.rs` | `github`: releases, assets, the one asset for a target | `vn-net` |
| Local model server | `vnp-host/ollama.rs` | `ollama`: tags, version, chat, generate | `vn-net` |
| Is it reachable? | `vnp-host/connectivity.rs` | `connectivity`: DNS and TCP reported separately | `vn-net` |
| Machine facts | `vnp-host/sys.rs`, `vnr-native/collect/host.rs` | `sys`: one snapshot, formatted | `vn-sys` |
| Theme and widgets | four copies of `theme.rs` / `widgets.rs` | `theme`, `widgets` | `vn-ui` |
| Icons, fonts, modal, mark | four copies | `icons`, `fonts`, `modal`, `brand` | `vn-ui` |
| App chrome | four copies of `app.rs` | `Chrome`, `Screen`, `View`, `launch`, `Prefs` | `vn-shell` |
| Background jobs UI | `vnp` worker/job board, `vnr` scan channels | `jobs::Jobs` | `vn-shell` |
| Headless UI tests | four hand-rolled harnesses | `draw`, `step`, `Drawn` | `vn-ui-test` |

## Next (interface clear, two consumers)

The full design, security model and priority order for the candidates below is in
[`UPSTREAM-CANDIDATES.md`](UPSTREAM-CANDIDATES.md). In particular, **PDF** and **Docker**
are worked out there in detail: `vn-pdf` (pure Rust, bounded, phased) and `vn-docker`
(a validated client, not a manager).

| Area | Why it is not here yet | Shape it should take |
| --- | --- | --- |
| **Safe file walk** | Three applications walk a folder three ways, each with its own depth and symlink rule. | `vn-platform::walk`: depth/entry caps, symlinks refused, cancellation, skips recorded rather than fatal. |
| **Download + verify + unpack** | It is three primitives in one pipeline; each needs its own error and its own cancel point. | `vn-net::download` (the writer half already exists in `http::get_to_writer`), `vn-platform::archive` (path-escape refusal, entry/byte/ratio caps), `vn-platform::hash` (exists). |
| **PDF text** | The vn-finance parser is 1,600 lines, works, and has an unbounded inflate — a decompression bomb. | `vn-pdf`: pure Rust, `miniz_oxide` only, `Limits` on every budget; text and positions, never a renderer. |
| **Download + verify + unpack** | It is three primitives in one pipeline; each needs its own error and its own cancel point. | `vn-net::download` (already the writer/stream half in `http::get_to_writer`), `vn-platform::archive` (zip unpack with a path-escape refusal), `vn-platform::hash` (exists) — one `install` helper built from them. |
| **Tray** | `tray-icon` + `ksni` is a platform matrix, and vn-ranger is the only application with a working one today. | `vn-platform::tray` behind a `tray` feature: one menu model, one event queue, `poll()`; vn-personal's stub becomes the second consumer. |
| **Autostart** | The per-OS text builders are pure and tested in vn-ranger; no second application has enabled it. | `vn-platform::autostart`: entry text built without I/O, then one idempotent writer per OS. |
| **Detect a program on PATH** | vn-launcher is the only caller, but the *rule* (absolute entries only, `PATHEXT`, no shell) is worth centralising. | `vn-platform::detect`: take a program name and return absolute candidates; the install spec stays in the launcher. |
| **Docker CLI** | One application (vn-personal), and its argv builders carry product decisions (`--cap-drop ALL`, pid limits). | `vn-platform::docker`: argv as data, `ps` parsing, service-name validation — the product keeps its flags. |
| **Git / GitHub CLI** | vn-personal shells out to `git` and to `curl`; a second caller is likely. | `vn-platform::git`: argv-as-data operations with a status and a streamed line; no credentials in the core. |
| **Elevation and power** | vn-ranger only, and both are OS-specific by nature. | `vn-platform::elevation` (is it elevated, can it elevate), `vn-platform::power` (on battery) once a second application needs them. |
| **Watch a folder** | vn-ranger wraps `notify`; vn-finance and vn-personal read on demand. | `vn-platform::watch`, with the pure `debounce` already here. |

## Downstream, and staying there

| Area | Repository | Why it stays |
| --- | --- | --- |
| Tax calendar, rule packs, estimates, NIF, receipt parsing | vn-finance | Portuguese tax law, not a primitive. |
| Vault, ledgers, document corpus, pack search | vn-finance | The product's data model. |
| Collectors: processes, autoruns, listeners, packages, tasks, flows | vn-ranger | Security domain; `vn-platform` gives it a runner and a snapshot. |
| Rules, findings, quarantine, clean, sigma, packs | vn-ranger | The product's decisions and its safety vocabulary. |
| Docker app plans, script allow-list, MCP table, Zotero, downloads catalog | vn-personal | Product policy. |
| Launcher catalogue, manifest, feed semantics, uninstall policy | vn-launcher | Product catalogue and policy. |
| Every page, every screen, every string | all four | The product. |

## What "better in vn-core" means concretely

These are the defects the survey found repeated, and what the shared version fixes:

1. **A file lock refused by another process was treated as acquired.** `try_lock_exclusive`
   returns `Ok(false)`, and four applications checked only the error. `InstanceGuard` now
   matches on the boolean.
2. **A job board drew every job twice** because the row was pushed in `spawn` and again on
   the `Started` event. The board owns the row and the event is notification only.
3. **A cancelled job was reported as a failure** where the cancel was inferred from a
   closed channel. The flag is now read, and `Cancelled` is its own outcome.
4. **A corrupt settings file could stop a window from opening.** `Load` makes corruption a
   sentence and the defaults.
5. **A URL opener that would have passed a query string was refused** because `&` was on a
   shell-metacharacter list while the opener uses an argument vector. The list now matches
   the real threat (operators, quotes, control characters), not a copy of one.
6. **Two pages of one window could disagree about the machine** because each called
   `sysinfo` at its own moment. `vn-sys::cached()` is one reading; a fresh one is a
   deliberate call.
7. **Each application had its own HTTP stack**, with different timeouts, different
   certificate handling and no byte cap. `vn-net::http` is one stack with one policy.
8. **Each application had its own palette** and its own contrast tests — or none. The
   palette is now tested for every accent in both modes.
