# Port plan — moving the suite onto vn-core 0.1.3

Companion to [`PLAN.md`](PLAN.md). This is the per-repository work order, file by
file, with the risk each step carries and the check that proves it done.

Nothing here is a rewrite. Each application keeps its crate layout, its pages,
its domain and its tests; what changes is where the foundation comes from.

---

## 0. The common shape of every port

Every downstream repository goes through the same five steps, in this order.
Doing them out of order is what makes a port unreviewable.

### Step 1 — depend, do not delete

Add the six crates as git-tag dependencies in `[workspace.dependencies]`, then
make the application crates depend on them. Nothing is removed yet. The build is
green with two copies of every foundation module.

Why: a port that deletes first cannot be diff-reviewed, because the reviewer
cannot tell a rename from a behaviour change.

### Step 2 — swap one module at a time, behind the compiler

For each foundation module, replace the local implementation with a re-export:

```rust
// crates/ui/src/theme.rs — the whole file, for one commit
pub use vn_ui::theme::*;
```

Every call site keeps compiling, and the diff is one line per module. If a call
site does not compile, the local API and the shared API disagree, and that is a
fact to resolve *before* deleting anything.

### Step 3 — delete the local copy and its tests

The shared crate carries the tests now. The local test module is deleted with
the implementation — except where the local test asserts something specific to
this application's palette or strings, which moves to the application's own
`brand` test.

### Step 4 — adopt the shell

Replace the hand-rolled `impl eframe::App` chrome with `vn_shell::launch` +
`Chrome`. This is the only step that touches `main.rs` and `app.rs`, and it is
done last because it is the one with real behavioural risk (focus, close-to-tray,
keyboard).

### Step 5 — prove it

Before the pull request is opened:

```
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo xtask ci            # where the repo has one
cargo build --release --locked -p <binary>
```

and the acceptance checks in the repository's own section below.

---

## 1. vn-launcher (first)

**Why first:** smallest of the four (12.8k LOC), the closest to the target
shape, and the only one on egui 0.36 — so it pays the upgrade cost once and
proves the path for everybody else.

**Current shape:** `vnl-core` (4.1k, pure), `vnl-native` (2.2k, IO), `vnl-ui`
(4.8k, egui), `apps/vn-launcher` (1.2k, eframe), `xtask` (119).

### 1.1 The egui 0.36 → 0.37 upgrade

Do this first, as its own pull request, while the code is still local:

| 0.36 | 0.37 |
| --- | --- |
| `fn update(&mut self, ctx: &Context, frame: &mut Frame)` | `fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame)` |
| `egui::TopBottomPanel::top(..)` / `SidePanel::left(..)` | `egui::Panel::top(..)` / `egui::Panel::left(..)` |
| `Context::run(..)` | `Context::run_ui(..)` |
| `ui.close_menu()` on a menu | `ui.close()` |

Files touched: `apps/vn-launcher/src/shell.rs` (`impl eframe::App`),
`crates/ui/src/app.rs` (panels), `crates/ui/tests/render.rs`
(`Context::run_ui`). Nothing else should need to change; if it does, record it
in the port pull request because the other two 0.37 applications have the same
call sites.

### 1.2 Module mapping

| Local | Becomes | Notes |
| --- | --- | --- |
| `crates/core/src/time.rs` | `vn_core::time` | verbatim; keep the 8 tests |
| `crates/core/src/platform.rs` | `vn_core::target` | `Os`/`Arch`/`Target`, `slug()`, `default_extensions()` |
| `crates/core/src/version.rs` | `vn_core::version` | `Tag::parse`, `is_newer -> Option<bool>` |
| `crates/ui/src/theme.rs` | `vn_ui::theme` | delete local; `ThemeChoice` moves to `vn_ui` |
| `crates/ui/src/fonts.rs` | `vn_ui::fonts` | assets move to `vn-core/assets/fonts` |
| `crates/ui/src/icons.rs` | `vn_ui::icons` | keep `Icon::Crystal` as `Mark::Crystal` |
| `crates/ui/src/widgets.rs` | `vn_ui::widgets` | `Tone`/`Notice` come from `vn_core::notice` |
| `crates/ui/src/app.rs` (chrome) | `vn_shell::chrome` | `Tab` becomes `impl Screen` |
| `crates/native/src/paths.rs` | `vn_platform::paths` | `Paths::for_app("vn-launcher")` |
| `crates/native/src/cache.rs` | `vn_net::cache` | generic TTL cache |
| `crates/native/src/http.rs` | `vn_net::http` | user agent becomes data |
| `crates/native/src/feed.rs` | `vn_net::github` | releases and the one asset for a target; the catalogue stays |
| `crates/native/src/launch.rs` | `vn_platform::runner` + `::open` | split: spawn vs URL/path |
| `crates/native/src/detect.rs` | `vn_platform::detect` | generic half; `DetectSpec` stays |
| `apps/vn-launcher/src/settings.rs` | `vn_shell::prefs` | `JsonFile<Settings>` in the data dir |
| `apps/vn-launcher/src/worker.rs` | `vn_shell::jobs` + local | the feed thread stays; the board is shared |

**Stays:** `vnl-core::{catalog, manifest, asset, release, checksum, repo,
status, error}`, `vnl-native::{feed, user_catalog, uninstall}`, all six views,
the settings schema, `worker.rs`'s `Request`/`Response` types.

**Deletes:** `crates/ui/src/{theme,fonts,icons,widgets}.rs`,
`crates/native/src/{paths,cache,http}.rs`, the chrome half of
`crates/ui/src/app.rs`, `apps/vn-launcher/src/settings.rs`.

### 1.3 Acceptance

- the app opens, the rail draws the five tabs, Ctrl+1..5 work;
- light/dark switch survives a restart (this is new: 0.36 persisted via eframe
  storage, 0.37 uses `JsonFile`);
- a catalogue check completes and the progress indicator stops;
- `cargo xtask ci` green; the three release archives build.

---

## 2. vn-personal (second)

**Why second:** it is where the UI kit and the job board were copied *from*, so
porting it proves the generic shell reproduces the application it was modelled
on. It also has the CLI, which proves the headless half links without egui.

**Current shape:** `vnp-core` (3.1k), `vnp-host` (3.0k), `vnp-ui` (6.2k),
`apps/vn-personal` (1.4k), `apps/vn` (0.6k), `xtask` (0.3k).

### 2.1 Module mapping

| Local | Becomes |
| --- | --- |
| `crates/ui/src/theme.rs` | `vn_ui::theme` + `BRAND` (accent teal) |
| `crates/ui/src/widgets.rs` | `vn_ui::widgets` (the `table`/`Cells` API is the reference implementation) |
| `crates/ui/src/modal.rs` | `vn_ui::modal` verbatim |
| `crates/ui/src/icons.rs` | `vn_ui::icons`; delete the 10 unused finance-era variants |
| `crates/ui/src/fonts.rs` | `vn_ui::fonts` |
| `crates/ui/src/brand.rs` | `vn_ui::brand` geometry + local inlay |
| `crates/ui/src/app.rs` (chrome) | `vn_shell::chrome`; `Page` becomes `Screen` |
| `crates/core/src/time.rs` | `vn_core::time` |
| `crates/core/src/system.rs` | `vn_core::bytes` |
| `crates/core/src/state.rs` (`Load`, `JobId`, `JobOutcome`, `JobRow`, `Notice`, `NoticeTone`) | `vn_core::{load, job, notice}` |
| `crates/core/src/output.rs` | `vn_core::output`; `Tag` stays |
| `crates/host/src/runner.rs` | `vn_platform::runner` |
| `crates/host/src/instance.rs` | `vn_platform::instance` |
| `crates/host/src/store.rs` (`write_atomic`, `now_*`, `folder_writable`) | `vn_platform::store` + `vn_core::time` |
| `crates/host/src/browser.rs` | `vn_platform::open` |
| `crates/host/src/paths.rs` mechanics | `vn_platform::paths` |
| `crates/host/src/ollama.rs` | `vn_net::ollama` | the HTTP/1.1 client disappears with it |
| `crates/host/src/connectivity.rs` | `vn_net::connectivity` |
| `crates/host/src/sys.rs` | `vn_sys::snapshot` |
| `apps/vn-personal/src/worker.rs` `spawn_job` | `vn_shell::jobs::Jobs` |

**Stays:** `vnp-core::{apps, docker, scripts, library, downloads, peripherals,
mcp, dependencies, net, settings}`, `vnp-host::{docker, apps, git, library,
downloads, bib, scripts, peripherals, dependencies, github, ollama, sys,
connectivity}`, all 14 pages, `World`, `Action`, `Event`, the CLI.

**Fixes while porting** (recorded because they are real defects found in the
survey, not refactors):

- `OutputState::filter`/`follow`, `World::logs_for`, `World::last_page` and
  `NetView::target` have no readers — the state lives in `Window`. Keep one
  copy, in `Window`, and delete the dead fields.
- `Action::BibSync` and `vn mcp serve` / `vn tray` answer with a placeholder.
  Either wire them or say so in the UI; a placeholder that looks like a feature
  is worse than an absent menu item.
- `docs/MCP-FUNCTIONS.md` and the file on disk differ in case, which breaks on
  Linux. Rename to `mcp-functions.md` or fix the links.

### 2.2 Acceptance

- the CLI (`vn`) builds and runs with **no** `vn-ui`/`vn-shell` in its graph
  (`cargo tree -p vn` shows no egui);
- all 14 pages draw, `--page` opens each one;
- a long job (docker pull, script run) starts, reports, cancels and records
  `Cancelled` — not `Failed` — in the job row;
- the log file is written under the data directory by `vn_platform::log`.

---

## 3. vn-finance (third)

**Why third:** it has the cleanest layering and the strictest promise — no
socket at all. It is the test of whether `vn-core` + `vn-platform` alone are
enough, with `vn-net` absent from the lockfile.

**Current shape:** `vnf-core` (13.8k), `vnf-store` (4.1k), `vnf-ui` (8.1k),
`apps/vnfin` (0.2k), `xtask` (0.7k).

### 3.1 Module mapping

| Local | Becomes |
| --- | --- |
| `crates/core/src/dates.rs` | `vn_core::time` (civil arithmetic) |
| `crates/core/src/money.rs` formatting half | `vn_core::money` |
| `crates/store/src/atomic.rs` | `vn_platform::store` |
| `crates/store/src/lock.rs` | `vn_platform::instance` (lock half) |
| `crates/store/src/clock.rs` | `vn_core::time` (`now_iso8601`, `now_epoch_millis` are passed in) |
| `crates/store/src/location.rs` (`Env`, precedence, pointer) | `vn_platform::paths` |
| `crates/ui/src/theme.rs` | `vn_ui::theme` + teal `BRAND` |
| `crates/ui/src/widgets.rs` | `vn_ui::widgets` |
| `crates/ui/src/icons.rs` | `vn_ui::icons` |
| `crates/ui/src/app.rs` chrome | `vn_shell::chrome` |

**Stays:** everything in `vnf-core` except the two generic modules above,
`vnf-store::{vault, model, pack, corpus, documents, risk, settings}`,
`vnf-ui::pages/*`, `session.rs`, `brand::TILE`, `apps/vnfin/src/clock.rs`
(the Lisbon DST rule is domain).

**Deletes:** `vnf-store/{atomic, lock, clock, location}` — four modules and
their tests, replaced by two crates.

### 3.2 Specific work

- `settings.json` keeps its shape (`{ "theme": "dark" }`) because it is a
  contract with every existing vault; it is now written by
  `vn_platform::store::JsonFile`.
- The "no network crate in the lockfile" audit moves from `xtask` into
  `vn_core`'s own audit list, so it is checked in CI against the shared graph
  too.
- `docs/PORT-TO-RUST.md` claims a release matrix of three and a single-instance
  hand-off that does not exist; correct it in the same pull request.

### 3.3 Acceptance

- `cargo tree -p vnfin` contains no `ureq`, `rustls`, `reqwest`, `hyper`,
  `native-tls` (the promise, re-proved on the shared graph);
- an existing vault written by the TypeScript reference still opens
  (`crates/store/tests/legacy_vault.rs`, unchanged);
- the eleven pages still render; the WCAG contrast tests now live in `vn-ui`
  and still pass for this application's accent;
- `cargo xtask rules scaffold|diff` still works.

---

## 4. vn-ranger (last)

**Why last:** the largest (37k LOC) and the most native. Its platform plumbing
is the most complete in the suite — it is the source for tray, autostart,
elevation and the journal — so it ports last and contributes back what the
others do not have yet.

**Current shape:** `vnr-core` (12.3k), `vnr-native` (14.1k), `vnr-ui` (7.4k),
`apps/vn-ranger` (2.8k), `xtask` (0.7k).

### 4.1 Module mapping

| Local | Becomes |
| --- | --- |
| `crates/core/src/time.rs` | `vn_core::time` |
| `crates/core/src/watch.rs` (`Debounce`) | `vn_core::debounce` |
| `crates/core/src/schedule.rs` | `vn_core::schedule` |
| `crates/core/src/recovery.rs` | `vn_core::recovery` (action enum parameterised) |
| `crates/core/src/journal.rs` schema | `vn_core::journal` (record schema only) |
| `crates/native/src/instance.rs` | `vn_platform::instance` |
| `crates/native/src/paths.rs` | `vn_platform::paths` |
| `crates/native/src/store.rs` | `vn_platform::store` |
| `crates/native/src/hash.rs` | `vn_platform::hash` |
| `crates/native/src/collect/host.rs` (the sysinfo call) | `vn_sys::snapshot` | the collectors keep their own parsing |
| `crates/native/src/tray.rs` | `vn_platform::tray` (feature `tray`) |
| `crates/native/src/autostart/` | `vn_platform::autostart` |
| `crates/native/src/elevation.rs` | `vn_platform::elevation` |
| `crates/native/src/power.rs` | `vn_platform::power` |
| `crates/native/src/watch.rs` | `vn_platform::watch` |
| `crates/ui/src/theme.rs` | `vn_ui::theme` + Ember `BRAND` |
| `crates/ui/src/{widgets,icons,fonts}.rs` | `vn_ui::*` |
| `crates/ui/src/lib.rs` chrome | `vn_shell::chrome`; `View` becomes `Screen` |

**Stays:** `vnr-core::{model, rules, fields, pack, sigma, skills, flows,
report, action, diff, timeline, signature, content}`, `vnr-native::{collect,
scan, action, clean, quarantine, act, startup, signatures, content,
contentscan, structs, pack, soak, export}`, `vnr-ui::{views, act, clean,
world}`, `apps/vn-ranger` headless modes.

**Contributes upstream** (after the port): tray and autostart are the two
capabilities three applications need and none has; the journal chain and the
`cap-std` destructive-action discipline are candidates for `vn-platform` once a
second application needs them.

### 4.2 Specific work

- The window has four headless modes (`--report`, `--soak`, `--diagnose`,
  `--sigma`). They must keep working with `vn-shell` absent from their graph:
  keep the `main.rs` dispatch before `run_native`, exactly as today.
- `xtask test` deliberately checks rather than tests the app; keep that, and
  add `vn-shell`/`vn-ui` to the tested set.
- The language audit (`fix`, `infected`, `virus`, …) is ranger's and stays
  local; it is not a suite rule.

### 4.3 Acceptance

- headless `--report` produces the same JSON for the same fixture;
- the tray appears on all three OSes and its menu commands reach the app;
- a scan still reports progress, cancels, and journals `session started` and
  every action;
- `cargo xtask ci` green, including the optional `content-scan` feature.

---

## 5. Order of work across repositories

```
vn-core v0.1.3 ──► vn-launcher ──► vn-personal ──► vn-finance ──► vn-ranger
        │               │               │               │              │
        │               └─ egui 0.37 ───┴───────────────┴──────────────┘
        │
        └─ v0.2.0 takes back: tray, autostart, elevation, detect
```

Each arrow is a finished pull request in the downstream repository, merged to
its `dev`, released when its own gate is green. `vn-core` does not wait for all
four: a patch release can carry one application's fix without touching the rest,
because the unused crates are not compiled.

---

## 6. What we expect to learn, and where it goes

| Question | Answered by | Outcome |
| --- | --- | --- |
| Is the closure-based chrome enough? | vn-launcher | if not, a `ShellApp` trait replaces the closures in 0.2 |
| Is one `Brand` enough for four products? | all four | if an accent family is not enough, `Theme` grows a token override map |
| Does the job board survive real work? | vn-personal (docker), vn-ranger (scan) | progress may need a structured phase enum in 0.2 |
| Is `vn-ui-test` enough to replace four hand-rolled harnesses? | vn-launcher, vn-finance | if not, the missing helper is added there, once |
| Does egui 0.37 hold for a 14k-LOC UI? | vn-ranger | decides when the suite takes 0.38 |

Every answer is a `docs/CHANGELOG.md` entry and, where it changes an API, a
new `PLAN.md` revision — not a silent divergence in one repository.
