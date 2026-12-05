# Plan 0.2 — one core, a dark first frame, and a log you can follow

Status: **executed. The four ports are merged and released on the 0.3.x line.**

| Workstream | State |
| --- | --- |
| A — the core | A1 (dark title bar) and A2 (the log) shipped in **0.2.0**. A3 turned into three port-forced releases: **0.2.1** (brand as temp data), **0.2.2** (`Release::notes`), **0.2.3** (`Screen` moved to `vn-ui`). |
| A — the look as a value | **0.3.0**: `vn_ui::theme::Theme` (palette + `TypeScale` + `Spacing` + `Radii` + `Geometry`), `apply_theme`, fourteen more icons, five generic widgets. The downstream wave stays on the **0.3.x line** (0.3.1 … 0.3.9); there is no 0.4.0. |
| B — the ports | **vn-launcher 0.1.3**, **vn-personal 0.1.4**, **vn-finance 0.1.8**, **vn-ranger 0.1.9**, each a green pull request into its `main` with `dev` aligned and its release archive published. Personal and finance keep `vn-net` out (no TLS stack); ranger has no network. |
| C — the sync contract | `cargo xtask downstream` and [`docs/RELEASING.md`](RELEASING.md) shipped with 0.3.0's wave. A per-repository `core-pin` check and `docs/VN-CORE.md` are the one piece not yet enforced; until they are, the pin is a review obligation, not a red build. |
| D — the wave-five report | Written: [`docs/UPSTREAM-CANDIDATES.md`](UPSTREAM-CANDIDATES.md) §12 — what the ports took, what they kept, the gaps they found, and what the wave proved wrong. |

The application version rule the ports follow: an application keeps its own `0.1.x` and takes a
patch bump when it adopts a core tag — launcher `0.1.2 → 0.1.3`, personal `0.1.3 → 0.1.4`,
finance `0.1.7 → 0.1.8`, ranger `0.1.8 → 0.1.9`.

- **A1 (title bar)** and **A2 (log)** are implemented on `dev` and tagged `v0.2.0`.
  The proof is in `vn-ui::theme` and `vn-shell::chrome` (both modes), the writer and
  filter in `vn-platform::log` / `vn-core::log`, and the live view in `vn-shell::logs`.
  `docs/LOG.md` is the operator's page.
- **A3 (port blockers)** moved into Workstream B on purpose: the launcher pilot is what
  discovers them, and cutting 0.2.0 first means every downstream port pins one tag and one
  release note. A blocker found later is 0.2.1 and a one-line pin bump.

It covers four things, in the order they have to happen:

1. `vn-core` starts dark in the *window's* title bar, and proves it with a test.
2. `vn-core` grows a logging system a person can follow, in real time, per module.
3. Each of the four downstream repositories drops its local foundation and depends on
   one exact `vn-core` tag; one pull request to `main` each.
4. The port produces a written answer to "what is still not in the core, and should be".

The per-file migration detail already exists in [`PORT-PLAN.md`](PORT-PLAN.md). This page
adds what that document does not decide: the release shape, the log design, the proof for
the title bar, the branch and pull-request mechanics, and the order of the four ports.

---

## 1. What the survey found

Measured in this checkout on 2026-12-05, not assumed:

| Fact | Evidence |
| --- | --- |
| `vn-core` is at `v0.1.7` on `dev` and `main`; both point at `727e8a3`. | `git log`, `git ls-remote` |
| The gate is green: 488 tests at the survey, 509 after A2, fmt, clippy and every audit. | `cargo xtask ci` |
| Every `v*` tag is pushed. A clean crate can depend on `tag = "v0.1.7"`. | `git ls-remote --tags`; a throwaway crate fetched `vn-core`, `vn-ui` and `vn-shell` from the tag |
| All four downstream repositories compile today. | `cargo check --workspace --all-targets` in each |
| None of them depends on a `vn-*` crate. Each carries its own `core`/`ui`/`native` or `host` crates. | their `Cargo.toml`, `crates/` |
| `vn-launcher` is the only one on egui 0.36.2; the other three are on 0.37. | `Cargo.lock` |
| `dev` equals `main` in launcher, personal and ranger; finance is one commit ahead (the title-bar fix). | `git rev-list main..dev` |
| CI in every downstream repo runs on `pull_request → main`, on `windows-latest`, and is called **CI** (not `Gate`). | `.github/workflows/ci.yml` |
| All four already contain a copy of `refresh_window_theme` — including the launcher. | `theme.rs` in each |
| The launcher's code already uses the egui 0.37 call shapes (`Panel`, `App::ui`) on 0.36.2, so the bump is smaller than `PORT-PLAN.md` predicted. | `crates/ui/src/app.rs`, `apps/vn-launcher/src/shell.rs` |

Two consequences:

- **The duplication is real, so "erase the old code" is a measurable deletion**, not a
  re-export: roughly 3–6 kLOC per application of theme, widgets, fonts, icons, chrome,
  paths, store, instance, runner, HTTP, cache and feed.
- **The title-bar fix is present but unproven.** `vn-ui::theme::refresh_window_theme`
  exists and `vn-shell::chrome` calls it, but `vn-core` has none of the regression tests
  that `vn-finance` wrote for the same fix (`theme.rs` there has a four-frame command
  assertion). The first work item is therefore *reproduce, prove, and only then change*.

---

## 2. Rules this plan holds itself to

1. **An exact tag, never a branch or a path, in a committed manifest.** During a port a
   contributor may use `[patch]` locally; the pull request does not contain it.
2. **One pull request per repository, into `main`.** The branch is cut from that
   repository's `dev` (which is where `AGENTS.md` says work lands), and the pull request
   body names what was deleted and what proves it.
3. **The core gains no domain type.** A module moves up only when two applications need
   it and its interface names no product concept. `money`, tax rules, findings, catalogue
   policy and quarantine stay downstream.
4. **Deletion is the acceptance test.** At the end of a port, `grep` for the old
   implementation in that repository finds nothing: `theme.rs`, `widgets.rs`, `fonts.rs`,
   `icons.rs`, `modal.rs`, `brand.rs`, the chrome half of `app.rs`, `paths.rs`,
   `store.rs`, `instance.rs`, `runner.rs`, `browser.rs`. A temporary adapter is allowed
   while a port is in flight; it is removed in the same pull request.
5. **The gate is the gate.** `cargo fmt --all --check`, `cargo clippy --workspace
   --all-targets -- -D warnings`, `cargo test --workspace`, `cargo xtask ci` where it
   exists, and `cargo build --release --locked` for the binary.
6. **No `unsafe`, no new dependency, no clock in `vn-core`.** The existing audits keep
   their veto.

---

## 3. Workstream A — `vn-core` 0.2.0

### A1. The window starts dark, including its title bar

**The report:** launching with a dark preference gives a light title bar, or a light
caption that only corrects itself later.

**What is already there:** `vn_ui::theme::refresh_window_theme` sends
`ViewportCommand::SetTheme` on the first focused frame, and `vn_shell::chrome::show` calls
it every frame. `vn-finance` has the same function plus a test that asserts the exact
per-frame command sequence.

**What is missing:** the test, and a guarantee about the *first frame a person sees*.

**A second reading of the report.** The demo's `WindowPrefs` derives `Default`, so
`dark: false`: a window with no preferences file opens **light**. The finance application
opens dark by default. If "starting dark mode" means "the suite's template should open
dark", the fix is one default and one test; if light is deliberate for the reference
application, the plan says why in `docs/UI.md`. This is settled in the same pull request,
because it changes what "correct" means for the first frame.

**Observed today:** the running `vn-core 0.1.7` window on this machine has a dark title
bar *in the steady state* (captured 2026-12-05). That does not settle the first frame;
it is exactly why the reproduction is a recording and not a screenshot.

**Work:**

1. **Reproduce.** A matrix, recorded: cold start and warm start; light and dark desktop;
   window focused on launch and launched unfocused; Windows first, then a macOS/Linux
   spot check. Capture the first two seconds (a screen recording, not a single
   screenshot) so "it corrects itself" and "it was never wrong" are distinguishable.
2. **Port the regression test** from `vn-finance` into `vn-ui::theme`:
   frame 0 asks for a repaint and sends nothing; the first focused frame sends exactly one
   `SetTheme`; no later frame sends another.
3. **Test the in-window bar too.** A `vn-ui-test` test draws the full `Chrome` in dark and
   asserts the top panel's painted fill equals `theme::palette(ctx).surface`. This covers
   the other reading of "the top bar": the 64-point strip inside the window.
4. **Fix, in this order, only as far as the reproduction requires:**
   - if the first *focused* frame is already correct, the fix is the proof and a comment
     that says why the command is sent twice;
   - if the first visible frame is still wrong, create the window with
     `ViewportBuilder::with_visible(false)` and reveal it with
     `ViewportCommand::Visible(true)` + `Focus` on the frame after the theme command has
     been sent. The delay is one frame (about 16 ms), and it removes the flash instead of
     correcting it. This is the fallback, not the default, because hiding a window has its
     own failure modes (a window that never shows if the first frame panics).
5. **Docs.** `docs/UI.md` already states the guarantee; add the test names. `CHANGELOG.md`
   gets a `Fixed` entry. No downstream API changes, so no `Upgrading` note.

**Branch:** `fix/title-bar-first-frame` → `dev`. **PR title:** `fix(ui): the title bar is
dark on the first frame it is seen`.

**Done when:** the test fails on the current code when the one-shot is removed, passes
with it, and a cold-start recording shows no light caption in any visible frame.

### A2. The log system — follow the modules, in real time

**The request:** a very good log system, so logs from the modules can be followed, in pure
safe real-time Rust.

**What exists:** `vn_platform::log::init` installs one `log::Log` that formats
`<iso> <LEVEL> target: message`, appends under `<data>/logs/<app>.log`, rotates once at
8 MiB, and mirrors to stderr in debug. It takes a single level; `RUST_LOG` is parsed for
the strictest level only. The window's Log page in the demo is a `Vec<String>` of
hand-pushed strings, not the log.

**What "real-time" means here:** the same meaning as wave two. No unsafe, no blocking on
the UI thread, bounded work, and the cost stated as a class.

| Part | Class | Why |
| --- | --- | --- |
| `vn_core::log` parse/format | F | per visible row; borrowed when possible |
| `vn_platform::log` sink | P | per call; a bounded channel, never a blocking write |
| file writer thread | A | per record batch; file I/O off the frame |
| `vn_shell::logs` view | F/P | drain with `try_recv`, draw a bounded window |

**Shape:**

```
vn-core::log        pure: Level, Record, Directive, parse, format, filter match
      ▲             (no clock: the timestamp is a field; no thread; no I/O)
      │
vn-platform::log    LogConfig, init_with, LogHandle
      │             writer thread + bounded sync_channel, rotation, retention,
      │             panic hook, dropped counter, tail(path, offset), subscribe
      │
vn-shell::logs      Logs view: level + target filter, search, follow/pause,
                    bounded Window<Record>, reveal file, copy, dropped count
```

**Decisions inside it:**

1. **The facade stays `log`.** No second logging stack, no `tracing`, no new dependency.
   Every crate already writes `log::info!` with a module target; the target *is* the
   module filter.
2. **Per-target directives.** `RUST_LOG`-shaped and config-shaped:
   `vn_platform=debug,vn_net::http=warn,vn_finance=info`. Longest prefix wins; an
   unparseable directive is reported, not silently dropped. A missing level means `info`.
3. **The writer never blocks the caller.** `sync_channel(4096)`; `log()` uses `try_send`,
   and a full channel increments `dropped` instead of waiting. `flush()` and `Drop` wait,
   because that is the one place a person asked to wait. The counter is visible in the
   window, so "the log is missing lines" is never a mystery.
4. **Text by default, JSONL on request.** Text keeps today's format and `grep`; JSONL is
   one record per line with `time`, `level`, `target`, `message`, `file`, `line`. The
   viewer reads both through `vn_core::log::parse`.
5. **Rotation by size and retention by count.** `MAX_LOG_BYTES` stays 8 MiB; keep
   `<app>.log.1..N` (default 3). Rotation happens on the writer thread, so the frame never
   pays for a rename.
6. **Panic hook.** `set_hook` writes one `ERROR` record with the payload and the location,
   then calls the previous hook. It uses no unsafe and does not unwind across FFI.
7. **Follow from outside the process.** `tail(path, offset, cap) -> (Vec<Record>, usize)`
   reads new bytes only, and reports a truncated or rotated file instead of replaying it.
   The window's "follow the file" mode polls this on a job, not on paint. A CLI in any
   application can do the same with no egui in its graph.
8. **Secrets.** The logger does not redact by itself: a log that hides what it was given is
   worse than one that does not. The rule is written in `docs/LOG.md` — log identifiers,
   never tokens or URLs with credentials — and `vn_core::text::safe` is for *display*, as
   the upstream candidates already state.
9. **What it does not become.** No remote sink, no syslog, no OpenTelemetry, no network.
   `vn-platform` has no socket and the promise stays.

**The window:** a real Log screen in the demo, and the same `Logs` view available to every
application:

- level chips (error/warn/info/debug) and a target field with the module list;
- search across message and target, using `vn_core::search` so `acao` finds `ação`;
- follow / pause; newest-first or oldest-first; a bounded `Window<Record>` (5 000);
- "open folder", "copy path", "copy selection", and the `dropped` count;
- selection shows `file:line`; no horizontal scroll for a long line (elided with
  `vn_core::text::elide`).

**Tests:** directive parsing table; the `try_send` drop path with a deliberately full
channel; rotation and retention; `tail` after truncation and after rotation; text and JSONL
round-trip; the panic hook writes one record; a headless `Logs` draw at the minimum window
size; a test that `Logs::pump` never reads a file.

**Docs:** new `docs/LOG.md` (the format, the levels, the directives, how to follow from a
terminal, what not to log), `ARCHITECTURE.md` §2.2, `README.md` one line, `CHANGELOG.md`.

**Branch:** `feat/log-live` → `dev`. **PR title:** `feat(log): follow the modules in real
time`.

### A3. What the launcher port needs from the core

The launcher is the pilot. Everything the other three would need is discovered there
first, and only what **two** applications need is added upstream. Known candidates from
reading the code today:

| Gap | Needed by | Shape |
| --- | --- | --- |
| a rail footer / status line | launcher ("data stays on this computer"), personal | `View::footer: Option<&dyn Fn(&mut Ui)>` |
| a page-header action slot | finance, ranger, personal | exists (`View::header_tools`); confirm it is enough |
| a grouped rail with counts | launcher, ranger, personal | exists (`Screen::group`, `View::badges`); confirm |
| a modal that returns an action | personal, finance, ranger | `vn_ui::modal` exists; the shell may need `Chrome::modal` |
| the title-bar rule | all five | A1 |

A gap is added with a test and a changelog line, not as a favour to one repository.

### A4. Release 0.2.0

- Bump `[workspace.package] version` and every crate; regenerate `Cargo.lock`.
- `CHANGELOG.md` section `0.2.0 — the window and the log` with `Added` (log) and `Fixed`
  (title bar).
- `README.md` pins move to `v0.2.0`; `docs/MODULES.md` gains the log row; `docs/PLAN-0.2.md`
  is linked from the README documentation table.
- Tag `v0.2.0`, push, let `release.yml` publish `vn-core-0.2.0-universal.zip`.
- `cargo xtask downstream` (new, §5) prints the four pins against the new tag.

---

## 4. Workstream B — the four ports

Same six commits in every repository. The order is deliberate: the build is green after
each one, so a reviewer can stop at any commit and still see a working application.

| Commit | What it does | Why this order |
| --- | --- | --- |
| 1 | `vn-*` git-tag dependencies + egui 0.37 (launcher only) + lockfile | the build proves the tag resolves before anything is deleted |
| 2 | delete the foundation module and rewire every call site to `vn-*` | one module per commit, compiler-driven |
| 3 | adopt `vn-shell` (`Chrome`, `Screen`, `Prefs`, `Jobs`, `launch`) | the behavioural risk; last of the drawing work |
| 4 | replace the ad-hoc logger with `vn-platform::log` + the `Logs` view | needs the shell's pump |
| 5 | bump the application version, correct its docs | the release note |
| 6 | the deletion report (files, lines, `cargo tree` before/after) | the PR body's evidence |

### 4.1 `vn-launcher` — first, the pilot

**Size:** 12.8 kLOC. `vnl-core` 4.1k, `vnl-native` 2.2k, `vnl-ui` 4.8k, app 1.2k.

**Why first:** the smallest, the closest to the target shape, and the one that pays the
egui 0.37 upgrade once. It also proves the core's `Screen`/`Chrome` against a real
nine-destination rail.

**Deletes:** `crates/ui/src/{theme,fonts,icons,widgets,app}.rs` and the chrome half of
`lib.rs`; `crates/native/src/{paths,cache,http,launch,detect}.rs`; the eframe-storage half
of `apps/vn-launcher/src/settings.rs`.

**Keeps:** `vnl-core::{catalog, manifest, asset, release, checksum, repo, status, error}`,
`vnl-native::{feed, user_catalog, uninstall}`, the six views, the worker's
`Request`/`Response`, the settings schema.

**Special work:** eframe `Storage` → `vn_platform::store::JsonFile`; the launcher's
`ThemeChoice` (Light/Dark/System) collapses into `vn_shell::WindowPrefs::dark` (the suite
is pinned, not system-following) — this is a visible behaviour change and gets a line in
the PR; the rail footer becomes `View::footer` or is dropped with a stated reason.

**Acceptance:** opens at 1400×900; all destinations draw; Ctrl+1..6 work; a catalogue check
completes and the spinner stops; light/dark survives a restart; `cargo xtask ci` green;
the three release archives build; `cargo tree -p vn-launcher` contains `vn-ui`, `vn-shell`,
`vn-platform`, `vn-core`, `vn-net` and no local foundation crate.

### 4.2 `vn-personal` — second

**Size:** 13.7 kLOC. `vnp-core` 3.1k, `vnp-host` 3.0k, `vnp-ui` 6.2k, app 1.4k, CLI 0.6k.

**Why second:** it is where the kit and the job board were copied *from*, and it has a CLI
that must link without egui — the proof that the headless half of the port is honest.

**Deletes:** `crates/ui/src/{theme,widgets,modal,icons,fonts,brand,app}.rs` (keep the page
modules and `world.rs`); `crates/host/src/{runner,instance,store,browser,paths,ollama,
connectivity,sys}.rs`; `apps/vn-personal/src/worker.rs`'s `spawn_job`.

**Keeps:** `vnp-core::{apps, docker, scripts, library, downloads, peripherals, mcp,
dependencies, net, settings, state}` (the generic halves of `state` move to
`vn_core::{load, job, notice}`), `vnp-host::{docker, apps, git, library, downloads, bib,
scripts, peripherals, dependencies, github, tray}`, all 14 pages, `World`, `Action`,
`Event`, the CLI.

**Fixes carried with the port** (found in the survey and already in `PORT-PLAN.md`):
dead `OutputState::filter/follow`, `World::logs_for`, `World::last_page`, `NetView::target`;
`Action::BibSync` and `vn mcp serve`/`vn tray` placeholders either wired or removed from the
menu; the `MCP-FUNCTIONS.md` case mismatch.

**Acceptance:** `cargo tree -p vn` has no egui; all 14 pages draw and `--page` opens each;
a long job reports, cancels and records `Cancelled`; the log file is written by
`vn_platform::log`; the tray stub still compiles.

### 4.3 `vn-finance` — third

**Size:** 26.8 kLOC. `vnf-core` 13.8k, `vnf-store` 4.1k, `vnf-ui` 8.1k, app 0.2k.

**Why third:** the strictest promise — no socket at all. It is the test of whether
`vn-core` + `vn-platform` are enough with `vn-net` absent from the lockfile.

**Deletes:** `vnf-store/{atomic, lock, clock, location}.rs`; `vnf-ui/{theme, widgets,
icons, app}.rs` (keep `pages/`, `session.rs`, `brand::TILE`); the date half of
`vnf-core/dates.rs` (the Lisbon DST rule in `apps/vnfin/src/clock.rs` stays).

**Keeps:** everything in `vnf-core` except the generic date arithmetic — `money` (the
repository's own, by the two-consumer rule), `nif`, `calendar`, `conditions`, `estimate`,
`profile`, `receipt`, `rollover`, `rules`, `sources`, `types`; `vnf-store::{vault, model,
pack, corpus, documents, risk, settings}`; the eleven pages.

**Special work:** `settings.json` keeps its shape (`{ "theme": "dark" }`) so every existing
vault opens; the legacy-vault test is unchanged; the "no network in the lockfile" audit
moves into the downstream `xtask` against the shared graph; `docs/PORT-TO-RUST.md`'s
release-matrix claim is corrected in the same PR.

**Acceptance:** `cargo tree -p vnfin` contains no `ureq`, `rustls`, `reqwest`, `hyper`,
`native-tls`; an existing vault still opens; the eleven pages render; contrast tests now
live in `vn-ui` and cover this accent; `cargo xtask rules scaffold|diff` still works.

### 4.4 `vn-ranger` — last

**Size:** 37 kLOC. `vnr-core` 12.3k, `vnr-native` 14.1k, `vnr-ui` 7.4k, app 2.8k.

**Why last:** the largest and the most native. It is the source for tray, autostart,
elevation and power, so it ports once those have a shared home, and it contributes back
what the others do not have.

**Deletes:** `crates/core/src/{time, watch, schedule}.rs` (the `Debounce` half),
`crates/native/src/{instance, paths, store, hash, autostart, elevation, power, watch}.rs`,
`crates/native/src/tray.rs` (behind `vn-platform`'s `tray` feature), the header half of
`crates/native/src/structs.rs` (now `vn-binary`), `crates/core/src/content/{pattern,ndb}.rs`
(now `vn-signature`), `crates/ui/src/{theme,widgets,icons,fonts}.rs`.

**Keeps:** `vnr-core::{model, rules, fields, pack, sigma, skills, flows, report, action,
diff, timeline, signature, content}`, `vnr-native::{collect, scan, action, clean,
quarantine, act, startup, signatures, content, contentscan, pack, soak, export}`, the
views, `world`, and the four headless modes.

**Special work:** `--report`, `--soak`, `--diagnose`, `--sigma` must keep working with
`vn-shell` absent from their graph — the `main.rs` dispatch stays before `run_native`. The
tray is the one feature that may need a `vn-platform` feature gate; if the port is the
second consumer, it is added in A3, not hacked locally.

**Acceptance:** headless `--report` produces the same JSON for the same fixture; the tray
appears on all three OSes and its commands reach the app; a scan reports progress, cancels
and journals; `cargo xtask ci` green including the optional `content-scan` feature.

### 4.5 The pull requests

- Branch: `port/vn-core-0.2.0`, cut from the repository's `dev`.
- Base: `main`. Where `dev` is ahead of `main` (finance), the pull request carries that
  commit too; the PR body says so.
- Title: `feat: <product> on vn-core 0.2.0`.
- Body: the six commit summaries, the deletion table (files and lines), the `cargo tree`
  before/after, the acceptance evidence, the screenshots at 1400×900 in both modes, and
  the one line a reviewer needs to review it: *"the pages are unchanged; the foundation
  moved"* or the exceptions.
- Labels: `port`, `0.2.0`.
- The PR is opened only after its gate is green locally; the cloud `CI` is the confirmation,
  not the first run.

---

## 5. Workstream C — the sync contract

"Synced with the releases of `vn-core`" has to be a check, not a habit.

**In every downstream repository:**

- `docs/VN-CORE.md`: the pinned tag, the four or five crates it takes, and the six steps
  to bump it.
- `cargo xtask core-pin`: reads `Cargo.toml` (no network, no dependencies) and fails when
  - a `vn-*` dependency has no `tag`, has a `branch`, or has a `path`;
  - two `vn-*` dependencies name different tags;
  - the tag does not match `^v\d+\.\d+\.\d+$`.
  It runs inside `ci`, so a stale pin is a red build.
- The application's `CHANGELOG.md` records which `vn-core` tag it ships with.

**In `vn-core`:**

- `cargo xtask downstream`: reads `../vn-finance`, `../vn-ranger`, `../vn-personal`,
  `../vn-launcher` when they exist, and prints `repository | pinned tag | current tag |
  state`. It is read-only and works offline; it never edits another repository.
- `docs/RELEASING.md`: tag → verify the archive → run `xtask downstream` → open the four
  pin-bump PRs (or state that this release changes nothing downstream).
- `docs/PLAN-0.2.md` (this page) is the record of the 0.2.0 migration; after it lands,
  `PORT-PLAN.md` points here for the executed order.

A reusable GitHub workflow that bumps the four pins on a `v*` tag is **not** proposed: it
needs a cross-repository token, and a bot that edits four repositories is a larger
security surface than a one-line `cargo xtask` and a pull request.

---

## 6. Workstream D — the report: what is still not in the core

The final deliverable is a table in `docs/UPSTREAM-CANDIDATES.md` (wave five) and a short
answer in the conversation. It is produced **after** the four ports, because the best
evidence is what the port had to keep.

The preliminary list, with the evidence already visible in the checkouts:

| Candidate | Consumers today | Two-consumer test | Verdict |
| --- | --- | --- | --- |
| **Tray** (`vn-platform::tray`, feature) | ranger (working), personal (stub) | passes | the one item left from wave one; needs a desktop session to verify |
| **Journal** — append-only, hash-chained session log with a torn-tail rule | ranger (`journal`), finance (audit log), personal (activity) | passes | `vn-core::lines` is the reader; the file half is missing. Candidate `vn_platform::journal` |
| **Update check** — "is there a newer release of this application" | launcher, personal | passes | `vn_net::github` exists; the policy (which asset, which channel) is the product's. Likely a thin `vn_net::update` |
| **App discovery / uninstall registry** | launcher, personal | passes, but policy-heavy | only the mechanics (where apps register, how to read an uninstall entry) move; the catalogue stays |
| **Shortcuts / menu entries** | launcher, personal | passes | `vn_platform::shortcut`: `.desktop`, `.lnk`, `.app` alias; built as data like `autostart` |
| **System snapshot beyond `vn-sys`** — processes, listening ports, services | ranger (collectors), personal (system page) | passes for the *shape*, not the parsing | candidate `vn-sys` extension behind features; the collectors' domain stays |
| **Charts / sparklines** | finance, ranger, personal | passes if three keep drawing them by hand | candidate `vn_ui::chart`; measure first, because a chart is opinionated |
| **Backup / restore a data folder** | finance (vault backup), personal (library) | passes | candidate `vn_platform::backup`; the retention policy stays downstream |
| **Money, NIF, tax calendar** | finance only | fails | stays |
| **Rule-pack signing** | ranger only | fails | stays until a second product signs |
| **Recovery of an interrupted operation** | ranger, maybe finance | unproven | survey during the ranger port; do not add speculatively |
| **Sigma, quarantine, clean, collectors** | ranger only | fails | stays |
| **Launcher catalogue / manifest semantics** | launcher only | fails | stays |

The report also names what the port *proved* about the current core: which of the 0.1.7
modules were actually taken, which were not, and whether `vn-pdf`, `vn-signature` and
`vn-binary` earned their parser door (the question `UPSTREAM-CANDIDATES.md` §10.4 left
open). A module that no downstream takes is moved back or deleted, not left to drift.

---

## 7. Order, checkpoints and estimates

| # | Checkpoint | Proves | Estimate |
| --- | --- | --- | --- |
| C0 | this plan approved | scope agreed | — |
| C1 | A1 merged to `dev` | the window is dark, tested | 0.5 day |
| C2 | A2 merged to `dev` | the log is followable, tested | 3–4 days |
| C3 | launcher pilot on `dev`, against a path patch | the core's API is enough for a real app | 1 week |
| C4 | A3 gaps closed, `v0.2.0` tagged | the API is stable for three more ports | 1–2 days |
| C5 | launcher PR to `main`, green | the port recipe works | 1–2 days |
| C6 | personal PR to `main`, green | the CLI stays headless | 1.5–2 weeks |
| C7 | finance PR to `main`, green | the no-socket promise survives | 1.5–2 weeks |
| C8 | ranger PR to `main`, green | the native half survives | 2–3 weeks |
| C9 | the report | what is left, with evidence | 1 day |

The estimates are focused human-equivalent time. The agent works faster on the mechanical
half (renames, imports, deletes) and no faster on the half that needs a desktop session
(tray, title bar, a real scan).

**What can run in parallel:** A2 (log) and the launcher spike do not touch the same files;
the personal, finance and ranger ports can be prepared against the same tag once C4 is
done, but their pull requests are opened in order so a failure does not become four
failures.

---

## 8. Risks, and what is done about each

| Risk | Mitigation |
| --- | --- |
| **The core's API does not fit a real page.** The kit is context-based (`theme::palette(ui.ctx())`); the applications pass `&Theme` explicitly. This is the largest unknown. | C3 is a pilot, not a promise. If the fit needs a compatibility layer, it is a named, timed adapter with a deletion date, and the PR says so. |
| **egui 0.36 → 0.37 breaks the launcher.** | The launcher already uses the 0.37 call shapes; do the bump as commit 1, before any deletion, and run its gate. |
| **The title bar is correct on this machine and wrong on another.** | The reproduction matrix includes an unfocused launch and a light desktop; the fix is the same on all platforms; the test asserts commands, not pixels. |
| **A port needs a core change after the tag.** | The tag is cut after the pilot. If a later port needs more, that is `0.2.1`, a one-line pin bump, and the reason is in the changelog — not an unpinned branch. |
| **A pull request is too large to review.** | Six commits with one purpose each; the deletion table and `cargo tree` diff in the body; the pages are untouched in commits 1–3 except for imports. |
| **CI differs between this machine and a runner.** | The downstream gate runs on `windows-latest`, which matches this machine; macOS/Linux are checked by the release matrix after merge, as they are today. |
| **A downstream repository loses behaviour the survey missed.** | Each PR keeps its existing tests and adds the acceptance list above; the release is cut only after the app has been opened by a person. |

---

## 9. Decisions requested

1. **Release number.** `0.2.0` for the log wave (recommended: it is a new suite release and
   the downstream pins move anyway), or `0.1.8` if the log is treated as additive.
2. **Port scope.** Full deletion of the local foundation and migration of every page to
   `vn-ui` (recommended, and what "erase the old code" asks for), or a compatibility layer
   kept for one release. The second is faster but leaves the old call sites in place.
3. **Application versions.** Keep each application's own version and bump its patch
   (recommended), or align all four to `0.2.0` with the core.
4. **The Log screen.** Add it to all four applications as part of their port (recommended),
   or only to the demo in 0.2.0 and to the applications later.
5. **Core `main`.** Push the two fixes to `dev` only (as asked), and open a `dev → main`
   release PR with the `v0.2.0` tag, or leave `main` to its usual release pull request.

Once these are answered, the work starts at C1. Nothing in this document has been
implemented yet.
