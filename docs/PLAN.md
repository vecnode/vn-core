# vn-core — the suite's shared core

**Status:** 0.5.2 is released. It delivers the A7 synthesizer core — fixed-capacity voice
allocation, an LFO, the first oscillator stack, a bounded audio-rate modulation matrix with
live signed row depths, and a voice builder/atlas with a shared LFO, per-voice filter and
velocity gain — plus the three-tab Audio page and the control-side spectrum path
(`vn-audio-analysis`, the device output tap and `vn-ui::chart::SpectrumChart`). It keeps the
0.4.9 A4 file/rate adapters and optional `vn-audio-session`/FLAC, and the 0.4.8 A2 graph
lifecycle and platform-neutral A3 device-truth slices. **The recorded A3 hardware rows, the
real input-callback guard and the 24-hour soak remain open; A5 musical time is next, plugin
hosting is deferred on request, and the remaining Helm gaps are in
[`AUDIO-HELM.md`](AUDIO-HELM.md) section 11 and [`AUDIO-SYNTH.md`](AUDIO-SYNTH.md).** 0.5.1 added
Helm's step and pyramid waveform families and a sub-oscillator shuffle, replaced the release
pipeline with a source zip on a single Ubuntu gate, and recorded the Helm front-end study, the
visualisation inventory and the Helm-shaped Audio page proposal in
[`AUDIO-HELM.md`](AUDIO-HELM.md), with the design reference at
[`mockups/audio-helm.html`](mockups/audio-helm.html). 0.5.2 opens the Audio page on a
Helm-shaped Synth tab over a real 32-voice `VoiceBuilder` plan with a live 1–32 polyphony
limit,
backed by the `vn-ui` audio widget module (including the playable `KeyboardView`) and pure
preview helpers in `vn-audio`. The keyboard drives the voice allocator; two shared LFOs plus
one per-voice LFO, three envelopes, the sixteen-row matrix, aftertouch, the five-node effects
chain and live modulation-source meters are live. The oscillator (two full oscillators with
transpose/tune/unison/detune/harmonize, bidirectional cross mod, noise, sub octave, feedback
with transpose/tune and four mixer levels), envelope (with delay/hold/curve and draggable
ADSR), and per-voice filter (with 12/24 dB low/high/band, blended-pass and shelf responses,
drive, invertible keytrack and envelope depth) controls are live. The step sequencer and
arpeggiator cards are live, a versioned patch bank saves and loads the Synth controls, and the
page carries pitch-bend range plus a MIDI/MPE byte parser/router, an OS MIDI input selector, a
per-voice envelope analysis card and a narrower keyboard beside the Voice · Dynamics card. The
Oscillators, Sub, Mixer, Filter, Envelopes, LFOs, Modulation, Feedback, Effects, Time/pattern,
Presets, Input, Analysis, Voice policy and Tempo sync comparison rows are closed. The Helm
audit in [`AUDIO-HELM.md`](AUDIO-HELM.md) section 11 is the remaining-work inventory; the
Modulation sources and Patch browser rows stay Partial, and the work includes
mod-wheel/pitch-wheel/random matrix sources, patch-browser search/banks/delete, formant
tuning and per-voice waveform/LFO traces. The reference application's MIDI input adapter is
delivered; the A5 musical-time transport remains open, a hardware MIDI capture remains open,
and plugin hosting is deferred.
The release keeps the capability work of this line: Processar previews the file it is
converting and reads as four steps, the assistant owns the page while its Ollama panel docks
beside it, keeps its conversations in `data/sessions`, trims the prompt to the model's window
and runs an approved tool off the worker with a timeout, the bibliography finds the managers on
disk, and the network page names the service behind each open port. The 0.2 plan and the 0.3.x
line are executed, except C3's update spike; the node graph delivered N1–N5 in 0.3.3–0.3.6,
and the port (M12) is delivered in 0.4.4. N6 stays deferred; the reference-product work is
recorded in [`PLAN-NODES.md`](PLAN-NODES.md), and the audio contract, risks and non-goals are
in [`AUDIO.md`](AUDIO.md), with the A2 record in [`AUDIO-A2.md`](AUDIO-A2.md), the A3 contract
and runbook in [`AUDIO-A3.md`](AUDIO-A3.md), the A4 delivery record in
[`AUDIO-A4.md`](AUDIO-A4.md), and the platform order and cpal audit in
[`AUDIO-PLATFORM.md`](AUDIO-PLATFORM.md). The A2 conformance and measurement are in
[`AUDIO-CONFORMANCE.md`](AUDIO-CONFORMANCE.md).
**Audience:** the maintainer and any contributor touching more than one `vn-*` repository.

This document is the contract. It states what `vn-core` is, what it is not,
where every shared piece came from, and how the four downstream applications
move onto it. Code follows this document; when the two disagree, the document is
wrong until it is changed deliberately in a pull request.

---

## 1. Summary

`vn-core` is the upstream of the `vn-*` desktop suite: a Rust workspace of
reusable crates plus one reference application, from which `vn-finance`,
`vn-ranger`, `vn-personal` and `vn-launcher` take their foundation instead of
copying it.

It exists because the four applications have already converged by copying. The
survey in §3 measured it: two of them share a `widgets.rs` at 98 % line
similarity and a `theme.rs` at 93 %, all four reimplement the same single
instance lock, the same atomic JSON write, the same path resolution, the same
process runner, the same headless render test, and the same CI and release
workflow. Every one of those copies is a place where a fix has to be applied
four times, and where a security review has to be repeated four times.

The repository therefore has two products:

1. **The crates** — `vn-core`, `vn-binary`, `vn-docker`, `vn-platform`, `vn-net`, `vn-pdf`,
   `vn-signature`, `vn-ui`, `vn-ui-test`, `vn-shell`, `vn-sys` — the shared foundation,
   versioned together and consumed by git tag.
2. **The reference application** — `apps/vn-core-demo`, a small but complete
   desktop app that exercises every shared capability. It is what the CI release
   zip contains, and it is the template a new `vn-*` application starts from.

The rule that keeps this useful: **a crate enters `vn-core` only when at least
two downstream applications need it.** Common code is not the goal; common
*contracts* are. Domain logic — Portuguese tax rules, endpoint scanning,
document management, the launcher catalogue — never moves here.

---

## 2. What was surveyed

Four repositories, read at their current heads, no files modified:

| Repository | Branch | Crates | Rust LOC | egui |
| --- | --- | --- | ---: | --- |
| `vn-finance` | `dev` | `vnf-core`, `vnf-store`, `vnf-ui`, `apps/vnfin` | ~29 000 | 0.37 |
| `vn-ranger` | `dev` | `vnr-core`, `vnr-native`, `vnr-ui`, `apps/vn-ranger` | ~37 300 | 0.37 |
| `vn-personal` | `dev` | `vnp-core`, `vnp-host`, `vnp-ui`, `apps/vn` + `apps/vn-personal` | ~14 600 | 0.37 |
| `vn-launcher` | `main` | `vnl-core`, `vnl-native`, `vnl-ui`, `apps/vn-launcher` | ~12 800 | 0.36 |

`vn-code` is JavaScript and out of scope by instruction.

### 2.1 Measured duplication

Exact-file and line-set comparison across the five trees (files over 400 bytes,
comments and blank lines removed):

| File pair | Similarity |
| --- | ---: |
| `vn-finance/ui/widgets.rs` ↔ `vn-personal/ui/widgets.rs` | **98 %** |
| `vn-finance/ui/theme.rs` ↔ `vn-personal/ui/theme.rs` | **93 %** |
| `vn-finance/ui/icons.rs` ↔ `vn-personal/ui/icons.rs` | **85 %** |
| `vn-ranger/ui/fonts.rs` ↔ `vn-personal/ui/fonts.rs` | **100 %** |
| `vn-ranger/assets/fonts/README.md` ↔ `vn-personal/…` | **100 %** |
| `vn-ranger/ui/theme.rs` ↔ `vn-personal/ui/theme.rs` | 55 % |
| `vn-finance/apps/vnfin/main.rs` ↔ `vn-launcher/main.rs` | 35 % |

The low figure for `vn-ranger` is not divergence of purpose: its palette has 25
roles named after its Ember accent, while the other two have 27–30 under generic
names. The *structure* is the same file.

### 2.2 Shared, and what each application calls it

| Capability | vn-finance | vn-ranger | vn-personal | vn-launcher |
| --- | --- | --- | --- | --- |
| Theme tokens + WCAG tests | `ui/theme.rs` | `ui/theme.rs` | `ui/theme.rs` | `ui/theme.rs` |
| Widget vocabulary | `ui/widgets.rs` | `ui/widgets.rs` | `ui/widgets.rs` | `ui/widgets.rs` |
| Painter-drawn icons | `ui/icons.rs` | `ui/icons.rs` | `ui/icons.rs` | `ui/icons.rs` |
| Embedded Inter + JetBrains Mono | — | `ui/fonts.rs` | `ui/fonts.rs` | `ui/fonts.rs` |
| Modal surface | inline | `widgets::dialog` | `ui/modal.rs` | inline |
| Top bar + rail + page header | `ui/app.rs` | `ui/lib.rs` | `ui/app.rs` | `ui/app.rs` |
| Single-instance lock | store lock | `native/instance.rs` | `host/instance.rs` | — |
| Atomic JSON write + retry | `store/atomic.rs` | `native/store.rs` | `host/store.rs` | app settings |
| Per-user path resolution | `store/location.rs` | `native/paths.rs` | `host/paths.rs` | `native/paths.rs` |
| Process runner + cancel | — | `native/scan.rs` | `host/runner.rs` | `native/launch.rs` |
| URL/path opener | — | `native/startup.rs` | `host/browser.rs` | `native/launch.rs` |
| Civil-date arithmetic | `core/dates.rs` | `core/time.rs` | `core/time.rs` | `core/time.rs` |
| Log line classification | — | — | `core/output.rs` | — |
| Job id/outcome/row | — | scan messages | `core/state.rs` | `Worker::Response` |
| Headless render test | `ui/tests/render.rs` | `ui` test module | — | `ui/tests/render.rs` |
| `xtask ci` + audits | `xtask` | `xtask` | `xtask` | `xtask` |
| CI + release shape | identical | identical | identical | identical |

### 2.3 The five facts the design has to respect

1. **egui 0.37 is the suite version, 0.36 is one application behind.** 0.37
   moved the frame entry point to `eframe::App::ui(&mut self, ui: &mut Ui, …)`,
   unified panels as `egui::Panel::{top,left,bottom}` and introduced
   `Context::run_ui`. Three applications already use it.
   `vn-launcher` is on 0.36.2 and must upgrade as part of its port (§8).
2. **The UI kit is already domain-free by construction.** `vn-personal`'s
   `widgets.rs` takes `&str`, never a tax or scan type; its `theme.rs` differs
   from `vn-finance`'s only in accent hue, window sizes and a stale comment.
   This is the cheapest, highest-value extraction.
3. **The application types are closed.** `Page`, `Action`, `World` and `Event`
   are concrete per application (14/42/24/29 variants in `vn-personal`). A
   shared shell must be *generic over them*, not own them.
4. **One application is a window, and one is a window plus a CLI.** Whatever is
   shared must be usable without egui and without eframe, so a headless binary
   can link `vn-core` + `vn-platform` + `vn-net` and nothing else.
5. **Two applications promise "no network".** `vn-finance` and `vn-ranger`
   audit the lockfile for HTTP/TLS crates. The HTTP client therefore cannot live
   in a crate they depend on, not even behind a feature: a disabled optional
   dependency still appears in `Cargo.lock` under resolver 3, and their audits
   read the lockfile.

---

## 3. Architecture

### 3.1 Repository shape

```
vn-core/
  Cargo.toml                 workspace: members, lints, profiles, versions
  crates/
    vn-core/                 pure: time, text, search, colour, window, diff, csv,
                             glob, the problem report
    vn-binary/               the shape of an executable, from its header
    vn-docker/               Docker as data: identifiers, argv, JSON parsers
    vn-graph/                the headless dataflow graph: nodes, typed pins, links
    vn-platform/             OS side effects: paths, store, instance, runner,
                             opener, hash, walk, archive, log
    vn-net/                  HTTP, download/install, cache, GitHub releases, Ollama,
                             connectivity (opt-in per app)
    vn-pdf/                  bounded PDF text: objects, pages, inflate, CMaps
    vn-signature/            body signatures: hex patterns and the .ndb line
    vn-sys/                  one snapshot of the machine (sysinfo)
    vn-ui/                   egui kit: theme, widgets, icons, fonts, modal, table
    vn-ui-test/              headless egui render harness
    vn-shell/                eframe shell: launch, chrome, screens, jobs, prefs
  apps/
    vn-core-demo/            the reference application: a consumer, never a dependency
  assets/
    fonts/                   Inter (x2), JetBrains Mono + OFL licences
  docs/
    PLAN.md                  this document
    PLAN-NODES.md            the current wave: graph, canvas and Graph screen
    MODULES.md               which downstream module lives here, and which is next
    ARCHITECTURE.md          the dependency law, module by module
    UI.md                    the design system in one page
  xtask/                     ci, fmt, lint, test, doc, dist, audit, new-app
  .github/workflows/         ci.yml, release.yml
```

### 3.2 The dependency law

```
vn-core        ← vn-platform ← vn-shell ← app
   ↑                ↑            ↑
   ├── vn-net       └── vn-ui ───┘
   └── vn-sys                 ↑
                          vn-ui-test (dev-dependency only)

vn-pdf  (bytes → pages; miniz_oxide is its only dependency — no vn-* crate)
vn-docker  (strings → an argv; serde_json is its only dependency — no vn-* crate)
vn-graph  (a graph → a graph edit; vn-core is its only dependency — no egui)
```

Written as rules, enforced by `xtask audit`:

* `vn-core` has **no dependencies at all**. No clock, no file, no thread, no
  `std::process`, no `std::net`, nothing inherited by the applications that use it.
* `vn-platform` is the only crate that reads a file, spawns a process or opens a
  socket-less OS service. It never depends on egui. (`vn-net` writes the two kinds of file
  it owns — a download's part file and its response cache — and nothing else.)
* `vn-net` is the only crate that opens a socket. `vn-finance` and `vn-ranger`
  never depend on it, so their lockfile audit keeps passing.
* `vn-sys` is the only crate that reads facts about the machine as a whole, and
  it is separate from `vn-platform` so that `sysinfo` is compiled only when an
  application asks for it.
* `vn-ui` depends on `egui` but **not** `eframe`. It draws; it does not own a
  window or an event loop, which is what makes it testable headlessly and
  reusable by any host.
* `vn-graph` is pure and headless: `vn-core` is its only dependency. The canvas may
  depend on it when `vn-ui::nodes` lands; the graph never depends on the UI.
* `vn-shell` is the only crate that depends on `eframe`.
* **The application is a consumer, never a dependency.** `cargo xtask audit`
  proves that no core crate's graph contains `vn-core-demo`.
* No crate in this workspace ships `unsafe`. `unsafe_code = "forbid"` at
  workspace level, plus a textual audit for the day a `build.rs` changes that.
* No crate in `vn-ui`/`vn-shell` blocks the UI thread: `xtask audit` rejects
  `std::fs::`, `std::process::`, `std::net::` and `thread::sleep` there. Side
  effects are data returned to the application shell; that is the "real-time"
  promise in machine-checkable form.

### 3.3 What moves, and what does not

| From | To | Class |
| --- | --- | --- |
| `theme.rs` (4 copies) | `vn-ui::theme` | generic; accent + metrics become `Brand` |
| `widgets.rs` (4 copies) | `vn-ui::widgets` | generic; Portuguese literals become parameters |
| `icons.rs` (4 copies) | `vn-ui::icons` | generic; pruned to the used set |
| `fonts.rs` (3 copies) | `vn-ui::fonts` + `assets/fonts` | generic |
| `modal.rs` / `widgets::dialog` | `vn-ui::modal` | generic |
| `brand.rs` geometry | `vn-ui::brand` | suite geometry shared, inlay per app |
| `app.rs` chrome/rail/header/notice | `vn-shell::chrome` | generic, parameterised by `Screen` |
| `main.rs` launch sequence | `vn-shell::launch` | generic, parameterised by `AppMeta` |
| `instance.rs` (3 copies) | `vn-platform::instance` | generic |
| `store.rs` atomic write (3 copies) | `vn-platform::store` | generic |
| `paths.rs` (4 copies) | `vn-platform::paths` | generic, app name is a parameter |
| `runner.rs` / `launch.rs` / `opener` | `vn-platform::runner`, `::open` | generic |
| `hash.rs` | `vn-platform::hash` | generic |
| `pdf.rs` (1,613 lines, unbounded inflate) | `vn-pdf` (P1–P4) | generic: bytes → pages, no tax |
| `docker.rs` argv + `parse_ps_line` | `vn-docker` + `vn-platform::docker` | generic: identifiers, argv, parsers; the app keeps its policy |
| `time.rs` / `dates.rs` | `vn-core::time` | generic |
| `format_bytes` | `vn-core::bytes` | generic |
| `Load<T>`, `JobId`, `JobOutcome` | `vn-core::load`, `::job` | generic |
| `Notice`/`NoticeTone` | `vn-core::notice` | generic |
| `output.rs` stripping/classification | `vn-core::output` | generic minus the app tags |
| `Debounce`, jittered schedule | `vn-core::debounce`, `::schedule` | generic |
| headless render tests | `vn-ui-test` | generic |
| CI, release, xtask, lints, toolchain | this repository | template + crates |

What stays downstream, without exception: rule packs, tax arithmetic, scan
collectors, quasi-deletion and quarantine, docker/Ollama/GitHub clients,
document libraries, launcher catalogues, every Portuguese string, every page.

---

## 4. The contracts

These are the APIs downstream code is written against. They are deliberately
small; every one of them was chosen because a downstream file already needed it.

### 4.1 `Brand` — the whole visual customisation of an application

```rust
pub struct Brand {
    pub name: &'static str,          // "vn-finance"
    pub tagline: &'static str,       // the line under the name in the top bar
    pub accent: Accent,              // five colours per mode: base, hover, fg, tint, border
    pub mark: Mark,                  // the suite crystal with this app's inlay
    pub geometry: Geometry,          // radius, rail width, window start/min
}

// The kit builds the palette from the brand and installs it once, before frame zero.
vn_ui::theme::install(ctx, BRAND);
vn_ui::theme::apply(ctx, dark);
```

The type scale, the spacing constants and the widget vocabulary are functions and
constants rather than a second value: there is one `Palette::for_brand(&brand, dark)`,
one `text_styles(heading)`, and a widget reads the palette from the context it is
drawing into.

Everything else is suite-wide and identical in all five products: the 30-token
palette's neutral roles, the type scale, spacing, radii, the WCAG tests. An
application supplies **one accent family, one mark, one name, one tagline** and
gets the suite look — which is what `vn-personal`'s own `docs/UI.md` already
says is the difference between the products ("only the accent family differs").

### 4.2 `Screen` — navigation as data

```rust
pub trait Screen: Copy + Eq + 'static {
    const ALL: &'static [Self];
    fn slug(self) -> &'static str;      // persisted, stable, never translated
    fn label(self) -> &'static str;
    fn subtitle(self) -> &'static str;
    fn group(self) -> &'static str;     // rail section heading
    fn icon(self) -> Icon;
}
```

`vn-shell::Chrome` renders the rail from `Screen::ALL`, groups by `group()`,
paints the badge count it is handed by a closure, persists `slug()`, and maps
`Ctrl/Cmd+1..9` onto the order of `ALL`. The application keeps its own `Action`
enum; the shell never inspects an action.

### 4.3 `Chrome` — the shell without owning the application

```rust
let mut chrome = Chrome::new(meta, first_screen, &prefs);

let output = chrome.show(ui, &View {
    badges: Some(&|screen| world.badge(screen)),
    status: Some(&|ui| top_bar_status(ui, &world)),
    header_tools: None,
    busy: world.busy(),
    notice: world.notice.clone(),
}, &mut |ui, screen| pages::show(ui, &world, screen));
// output.actions: the application's own Vec<Action>
// output.events:  SetScreen, SetDark, DismissNotice
```

The callback shape is chosen over an `App` trait on purpose: the applications
already have a `show` function that returns actions, and a closure adapts to it
without a wrapper type, without a lifetime parameter on the application struct,
and without making `World` implement anything.

### 4.4 Jobs — one vocabulary for background work

```rust
pub struct JobId(u64);
pub enum JobOutcome { Ok, Failed(String), Cancelled }

pub struct Jobs { /* cancel registry + rows */ }
impl Jobs {
    pub fn spawn<F>(&mut self, label: &str, started_unix: i64, work: F) -> JobId
    where F: FnOnce(&AtomicBool, &mut dyn FnMut(Progress)) -> Result<(), String>
             + Send + 'static;
    pub fn cancel(&mut self, id: JobId);
    pub fn pump(&mut self) -> Vec<JobEvent>;
    pub fn running(&self) -> usize;
}
```

Progress is a phase label plus an optional fraction — not a percentage invented
where none exists. The board guarantees three things the four applications
currently get wrong in at least one place: a job that panics becomes
`Failed`, a cancelled job becomes `Cancelled` (the flag is read, not inferred
from the channel closing), and every finished row is removed from the registry.

### 4.5 Storage — a file that is either the old value or the new one

```rust
pub struct JsonFile<T> { /* path, schema version */ }
impl<T: Serialize + DeserializeOwned> JsonFile<T> {
    pub fn load(&self) -> Load<T>;             // Missing | Loaded | Invalid(at defaults)
    pub fn save(&self, value: &T) -> Result<(), StoreError>;
}
```

Atomic replace: unique temp name, `sync_all`, rename, directory sync, and on
Windows four retries on a sharing violation. A corrupt file is reported and the
caller gets defaults — never a panic, never a lost window.

### 4.6 Instance — one window, and a way to raise it

```rust
pub struct InstanceGuard { /* pid file + fs4 lock */ }
impl InstanceGuard {
    pub fn acquire(dir: &Path) -> Result<Self, LockError>; // Running(pid) | Unwritable
}
pub fn request_wake(dir: &Path) -> io::Result<()>;          // second launch
impl InstanceGuard { pub fn take_wake(&self) -> bool; }     // live window focuses
```

The protocol is the one `vn-ranger` and `vn-personal` already implement
independently: an advisory lock on `window.lock`, a `window.wake` flag for the
running window, `--replace` support via a `window.stop` flag.

### 4.7 Paths — one policy, four names

`vn-platform::paths::Paths::for_app("vn-finance")` applies the suite policy,
which is the one every repository already follows and documents:

1. an absolute environment override (`VN_FINANCE_DATA_DIR`), refused if relative;
2. the platform's per-user data directory;
3. a writability probe, falling back to the local data directory with a
   user-facing note rather than a failed launch.

### 4.8 The rest of `vn-platform`

`runner` (process group, streamed lines, cooperative cancel, no console window
on Windows), `open` (URL with scheme and shell-metacharacter refusal, path,
reveal-in-file-manager), `hash` (streaming SHA-256 with a size cap and per-scan
cache), `walk` (bounded, deterministic, symlink-safe traversal), `archive`
(a zip unpack with a path-escape refusal and entry/byte/ratio budgets), `log`
(level-filtered stderr + rotating file under the data directory), `autostart`
(per-OS text built without I/O, then written idempotently), `detect` (absolute
`PATH` entries only), `watch` (a polling snapshot and diff over `walk`), `git`
(`status`/`pull`/`clone` as argv, no credential in a URL), `elevation` (is this process
elevated, from the OS's own facts, with no `unsafe`) and `power` (one battery reading,
cached). `vn-net` holds
`http` (10 s connect / 25 s global, byte cap, platform verifier), `download`
(part file, streamed digest, verified rename), `install` (download + unpack as
one pipeline) and `cache` (TTL'd JSON response cache).

### 4.9 `vn-pdf` — a document's text, with the limits in the type

```rust
let document = vn_pdf::extract_text(&bytes)?;      // Limits::default()
for page in &document.pages {
    println!("{}", page.text);                     // rows, top to bottom
}
for problem in &document.problems {
    println!("{}", problem.sentence());            // what could not be read
}
```

`load(bytes, &Limits)` is the only entry point that matters: it takes bytes and
returns pages, so an application reads the file under its own path policy. A
`PdfError` means there is no document; a `Problem` means there is one, with a
named gap. The crate is P1–P4 of [`UPSTREAM-CANDIDATES.md`](UPSTREAM-CANDIDATES.md) §2; a
corpus of real documents is the only proof left, and it belongs to the applications.

### 4.10 `vn-docker` — commands as data, and one executor

```rust
let command = vn_docker::Command::Logs { id: ContainerId::parse("web")?, lines: 200 };
let output = vn_platform::docker::run(&command, &docker::Options::default())?;
```

`vn-docker` validates an identifier once and builds the argv; it has no
`run`, `exec`, `prune`, `cp`, volume or network operation, so a caller cannot
express one by accident. `vn-platform::docker` runs that argv through the one
runner with a deadline, a per-stream cap, and a permission error turned into a
sentence rather than an elevation.

---

## 5. What a downstream application writes

The point of the exercise is that this is small. A new `vn-*` application is:

```toml
# Cargo.toml
[workspace.dependencies]
vn-core     = { git = "https://github.com/vecnode/vn-core", tag = "v0.1.7", package = "vn-core" }
vn-platform = { git = "https://github.com/vecnode/vn-core", tag = "v0.1.7", package = "vn-platform" }
vn-ui       = { git = "https://github.com/vecnode/vn-core", tag = "v0.1.7", package = "vn-ui" }
vn-shell    = { git = "https://github.com/vecnode/vn-core", tag = "v0.1.7", package = "vn-shell" }
```

```rust
// branding.rs  — the entire visual customisation
pub const BRAND: Brand = Brand {
    name: "vn-finance",
    tagline: "Um assistente fiscal local.",
    accent: Accent::TEAL,
    mark: Mark::Crystal,
    geometry: Geometry::SPACIOUS,
};

// screen.rs — navigation as an enum
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Screen { Overview, Ledger, Settings }

impl vn_shell::screen::Screen for Screen { … }

// main.rs — the launch sequence
fn main() -> eframe::Result<()> {
    let meta = AppMeta { brand: BRAND, app_id: "vn-finance", version: env!("CARGO_PKG_VERSION") };

    let paths = Paths::for_app("vn-finance", "VN_FINANCE").expect("a home directory");
    paths.ensure().ok();
    let log = vn_platform::log::init("vn-finance", &paths.log_dir, "info").ok();

    let Some(guard) = InstanceGuard::acquire(&paths.data_dir).ok() else {
        let _ = vn_platform::instance::request_wake(&paths.data_dir);
        return Ok(());
    };
    let prefs = Prefs::load(paths.data_file("window.json"));

    eframe::run_native(
        &meta.title(),
        vn_shell::native_options(&meta),
        Box::new(move |cc| {
            vn_shell::launch::install(&cc.egui_ctx, &meta, prefs.value().dark);
            Ok(Box::new(App::new(cc, meta, prefs, paths, log, guard)))
        }),
    )
}
```

Everything else — the rail, the page header, the notice, the confirmation
dialog, the keyboard map, the job board, the settings file, the logger, the
theme switch, the title-bar palette repair — comes from the crates.

---

## 6. Versioning and how downstream updates

* One workspace version, one git tag per release (`v0.1.7`). Every crate is
  versioned together even when only one changed: a mixed graph of `vn-ui 0.1`
  and `vn-shell 0.2` is a support question nobody should have to answer.
* Downstream depends on an exact tag, not a branch. `main` is the released
  line; `dev` is where the next one is built.
* **Every tag is followed by resetting `dev` to `main`**, so the branch is even with the
  release instead of carrying the pre-squash commits a squash merge leaves behind. Commit
  unreleased work first: the release is on `main`, and the next work starts from it.
* `cargo xtask upgrade <tag>` (in each downstream, provided by the port) rewrites
  every `vn-*` dependency to the new tag in one commit, runs `cargo update -p`
  for the eight crates and prints the changelog section for the span.
* Semver is honoured for the API: `0.x` minor bumps may break, patch bumps may
  not. `docs/CHANGELOG.md` carries an `Upgrading` note per release that names
  the downstream files each change touches.
* Until the API is stable at `1.0`, downstream pins and upgrades deliberately —
  no ranges, no `branch = "main"`.

---

## 7. CI and releases

The automatic workflows are `ci.yml`, `release.yml` and `release-assets.yml`. `quality.yml`
and `deny.yml` are manual; they do not run for every pull request or release.

### 7.1 `ci.yml` — one fast Ubuntu job

| Concern | Decision |
| --- | --- |
| Runner | `ubuntu-latest` only, 25-minute timeout. Linux is the fastest cold build and the cheapest minute. |
| Command | `cargo xtask ci`: fmt check → clippy `-D warnings` → tests → docs → audits. The same command a contributor runs. |
| Tests | the workspace tests, including the reference application's headless page tests. |
| Cross-platform proof | none in the workflow. Windows and macOS are not part of every pull request; a platform-specific change runs the gate locally on that platform before merge. |
| Cache | `Swatinem/rust-cache` keyed `vn-core-ubuntu`, `CARGO_INCREMENTAL=0`, `[profile.ci]` at opt-level 0 with line tables. |
| Triggers | `pull_request` (no branch filter, no path filter — a docs-only pull request must still report the required check) and `workflow_dispatch`. |
| Concurrency | `ci-${{ github.ref }}`, cancel in progress. |

The README's **tests badge** is the gate's sum of `passed`; refresh the number when a
release adds or removes tests, so the badge never claims a count the tree does not have.

### 7.2 `release.yml` — a tag, one source zip

A tag publishes the tagged repository as one zip:

```
vn-core-0.5.2.zip
```

The release job runs on Ubuntu, checks the version, changelog section, README pin and that
the tag is contained in `main`, runs `git archive` from the tag and attaches the zip. There
is no gate, MSRV, API, Windows/macOS or launcher job in the release; the pull-request gate is
the verification, and the release is a source package rather than a platform build. GitHub's
own `Source code (zip)` and `(tar.gz)` remain available for every tag.

`cargo xtask dist` still produces a native archive for the machine it runs on, for a
developer who wants one; a downstream product publishes native builds of its own.
`release-assets.yml` runs after publishing and keeps only the newest release's zip; older
releases keep their notes, their tag and GitHub's source archives.

"Super fast" is a budget, not an aspiration: a warm gate under two minutes, a cold gate under
six, and a release under five. `xtask` prints the elapsed time of each phase so a regression
is visible.

### 7.3 Branch protection

`main` is the released line:

* pull request required, `dev` is the working branch;
* the `Gate` check must pass;
* linear history, no merge commits, squash or rebase only;
* no force pushes, no branch deletion;
* administrators included — the rule applies to the maintainer too.

`dev` is unprotected: that is where the plan and the work live.

---

## 8. The port — delivered

The four applications moved onto the 0.3.x line: launcher 0.1.3, personal 0.1.4, finance
0.1.8 and ranger 0.1.9. The per-file record is in [`UPSTREAM-CANDIDATES.md`](UPSTREAM-CANDIDATES.md)
§12 and in git history; no separate port plan is kept.

---

## 9. Phases, milestones and pull requests

A **phase** is a body of work with one theme; a **milestone** is a marker inside it; a
**release** is a tag. Every change reaches `main` through one squashed pull request, so a PR is
the unit of review, a tag is the unit of consumption, and a phase is the unit of planning.

### 9.1 The phases

| Phase | Theme | Milestones | Pull requests | Releases |
| --- | --- | --- | --- | --- |
| Template | the egui application this repository grew out of | — | #1–#9 | — |
| Foundation | the workspace, the crate split, the UI kit, the shell, the demo | M0–M3 | #10 | 0.1.0 |
| Files | walk, archive, download, install | M4 | #11, #14 (and #12, the release fix) | 0.1.1 |
| Documents | `vn-pdf` P1–P4 | M5 | #15, #16, #17 | 0.1.2–0.1.4 |
| Tools | `vn-docker` | M6 | #16 | 0.1.3 |
| Desktop | autostart, detect, watch, elevation, power | M7 | #17 | 0.1.4 |
| Real-time-safe core | the code a frame runs: text, search, colour, time, window, diff, csv | M9 | #18 | 0.1.5 |
| Honest parser | the code that reads hostile bytes: report, ISO, glob, signature, binary | M10 | #19 | 0.1.6 |
| Rule language | one meaning per word: compare, lines, hex, import hash | M11 | #20 | 0.1.7 |
| Ports | the four applications move onto the core | M12 | — | 0.3.0–0.3.2 |
| Charts, geometry, graph model | the two kit modules and `vn-graph` N1 | — | — | 0.3.3 |
| Node engine | values, kinds, plan, evaluation, the worksheet | M13 (N2) | — | 0.3.4 |
| Node editor | the canvas and the Graph screen | M13 (N3–N6) | — | 0.3.5–0.3.7 |

Two facts the table makes visible. **A phase does not map to a release one-to-one**: 0.1.3
carried the end of Documents and all of Tools, and 0.1.4 carried the end of Documents, all of
Desktop and the PDF proof. **A PR is a release, not a feature**: the squash means one row per
tag, which is why the phase is the planning unit and the PR is the audit trail.

### 9.2 Milestones

| # | Milestone | State |
| --- | --- | --- |
| M0 | Plan + governance | **delivered**: this document on `dev`; `main` protected; `dev` created |
| M1 | Workspace skeleton | **delivered**: the crates + demo + xtask compile; `cargo xtask ci` green |
| M2 | Core + platform | **delivered**: time, bytes, load, jobs, notices; paths, store, instance, runner, open, hash, log; a unit test for each; audits pass |
| M3 | UI kit + shell | **delivered**: theme/widgets/icons/fonts/modal; chrome, launch, prefs; the demo with four screens, jobs and a settings file; headless render tests |
| M4 | Files and install | **delivered in 0.1.1**: `walk`, `download`/`install_zip`, `unpack_zip`, and the demo's folder job |
| M5 | Documents | **P1 in 0.1.2, P2–P3 in 0.1.3, P4 in 0.1.4**: `vn-pdf`, the bounded text reader and its fuzz proof |
| M6 | Tools | **shipped in 0.1.3**: `vn-docker` — validated identifiers, one argv per operation, total parsers; the executor in `vn-platform::docker` |
| M7 | Desktop | **autostart, detect, watch, elevation and battery in 0.1.4**; `tray` is ahead, and it needs a real desktop session to verify (`tray-icon` on Windows/macOS, `ksni` on Linux) |
| M8 | The release line | **running**: `v0.1.0` … `v0.5.2` released; one source zip per tag, with only the newest release keeping its zip |
| M9 | The real-time-safe core | **delivered in 0.1.5**: `text`, `search`, `color`, `time`, `window`, `diff`, `csv` — the seven modules of [`UPSTREAM-CANDIDATES.md`](UPSTREAM-CANDIDATES.md) wave two |
| M10 | The honest parser | **delivered in 0.1.6**: `report`, `time::parse_iso`, `glob`, `vn-signature`, `vn-binary` — wave three, and the parser door it established |
| M11 | The rule language | **delivered in 0.1.7**: `compare`, `lines`, `hex` and `vn-binary::import_hash` — one comparison for the two rule languages, one log reader, one name a digest makes |
| M12 | Downstream ports | **delivered**: launcher 0.1.3, personal 0.1.4, finance 0.1.8, ranger 0.1.9, each on an exact tag; the 0.3.x line closed the seams they found |
| M13 | The node graph | **N1 in 0.3.3, N2 in 0.3.4, N3–N5 in 0.3.5–0.3.6, and 0.4.5 polishes the canvas**: the model, the engine, the worksheet, the canvas, the file format and the Graph screen; N6 stays deferred — [`PLAN-NODES.md`](PLAN-NODES.md) |
| M14 | Polyphonic synthesizer core | **in progress under audio A7**: voice allocation with sustain, mono/legato and portamento (A7.1), an LFO with thirteen waveforms, phase and reset (A7.2), a bounded audio-rate modulation matrix and per-voice routing (A7.3), the oscillator stack (A7.4, now 12 waveforms with sub shuffle, seeded noise and sub octave), the voice builder/atlas (A7.6), two full oscillators with transpose/tune/unison/detune/harmonize, bidirectional cross modulation, noise, sub octave and integrated mixer levels, a measured harmonic/alias profile at 44.1/48/96 kHz, and A7.5 (three envelopes with delay/hold/curve and time inputs, envelope-time targets, filter envelope, 12/24 dB low/high/band, blended-pass and shelf filters, drive, invertible keytrack and envelope depth), feedback transpose/tune, modulation-source readback, the five-effect A7.7 slice, `StepSequencer`, `Arpeggiator`, a MIDI 1.0/MPE parser, the normalized pitch-bend path and the amplitude-envelope readback are delivered, and the reference app opens an OS MIDI input; plugin hosting is deferred and engine-level state remains — [`AUDIO-SYNTH.md`](AUDIO-SYNTH.md) |
| M15 | Helm-shaped Audio page | **H1 complete in 0.5.2; H2 slices, the H3 slice, H4 input and the Voice policy/Tempo sync rows delivered**: the Synth tab runs a 32-voice `VoiceBuilder` plan with a live 1–32 polyphony limit, a playable keyboard, allocator, two shared LFOs, one per-voice LFO, three envelopes, a sixteen-row matrix, a five-node effects chain, a tempo-synced editable step sequencer with independent sync/tempo/retrigger and a held-note arpeggiator with its own timing selectors; oscillator (two oscillators with transpose/tune/unison/detune/harmonize, bidirectional cross mod, noise, sub octave, feedback amount/transpose/tune and four mixer levels), envelope (with delay/hold/curve and draggable ADSR), per-voice filter (with 12/24 dB low/high/band, blended-pass and shelf responses, drive, invertible keytrack and envelope depth), aftertouch, pitch bend and range, live modulation-source meters, source chips/row highlights, effects controls, a versioned patch strip, a MIDI/MPE byte parser/router and a selected-voice envelope trace are live. The Oscillators, Sub, Mixer, Filter, Envelopes, LFOs, Modulation, Feedback, Effects, Time/pattern, Presets, Input, Analysis, Voice policy and Tempo sync comparison rows are marked done in [`AUDIO-HELM.md`](AUDIO-HELM.md); the reference app opens a selected OS MIDI input, plugin hosting is deferred, and H5 waveform/LFO/overlay views remain. The mockup is [`mockups/audio-helm.html`](mockups/audio-helm.html) |

The first three milestones were the first pull request. M4 shipped in 0.1.1, M5 across
0.1.2–0.1.4, M6 in 0.1.3, M7's five modules in 0.1.4, the seven wave-two vocabulary modules in
0.1.5, wave three in 0.1.6 and the ports in 0.3.0–0.3.2. `tray` remains the one deferred
session problem; M13 is the next phase, not a port.

### 9.3 The next phase: the node graph

**Ports (M12) are delivered.** The four applications take one exact tag, and the 0.3.x line
closed the seams the ports exposed: one `Tone`, chrome labels, `Chrome::set_screen`, the four
button kinds, a generated third-party notice, a release check and an accessible rail.

**The next phase (M13) is the node editor and the Graph screen.** [`PLAN-NODES.md`](PLAN-NODES.md)
is the plan: the model (0.3.3), the engine and worksheet (0.3.4), the `vn-ui::nodes` canvas,
the file format and a Graph screen (0.3.5–0.3.7). The reference application is not a downstream
application, so the crate is admitted by a deliberate exception: the demo is the first
consumer, and the next downstream port is the second proof and the API review. §4 of the plan
records the exception and its cost; this is not a silent weakening of the two-consumer rule.

**Charts, window geometry and the graph model are 0.3.3; the node engine and its worksheet
are 0.3.4 on `dev`.** The tags follow the merge. The next layer is the canvas editor and the
file format. `vn_ui::chart` is the line, bar and sparkline the three applications were drawing by
hand; `vn_shell::geometry` is the position, size and state the window remembers; `vn-graph`
is the headless model its editor will edit. The remaining candidate, in the order I would
argue it, none committed until a phase owns it:

1. **The tray** — still the one open item from wave one. Still a session problem rather than
   a module, and still needs a real desktop to verify.

---

## 10. Risks and non-goals

**Risks.**

* *Version skew.* The suite spans egui 0.36 and 0.37. Mitigation: pin 0.37 in
  the workspace, port `vn-launcher` first, and keep `vn-ui` free of `eframe` so
  the blast radius of an egui bump is the drawing code only.
* *Over-generalisation.* A shell generic over everything becomes a framework
  nobody can read. Mitigation: closures, not a trait per concern; a type enters
  `vn-core` only with two named consumers; the demo app is the canary.
* *The shared crate becomes the product.* Mitigation: domain code is refused at
  review. If a change is useful to one application, it belongs in that
  application.
* *Feature unification on the network crate.* Mitigation: `vn-net` is a separate
  crate, never a feature, so a lockfile audit in a no-network application keeps
  its meaning.

**Non-goals.** No plugin system, no scripting host, no database, no web view,
no WASM target, no mobile, no installer, no auto-updater, no telemetry, no
network call from `vn-core` itself. The crates are a foundation for four
applications, not a general-purpose GUI toolkit.
