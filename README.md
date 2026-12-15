# vn-core

OSS cross-platform pure Rust application template.

**The shared core of the `vn-*` desktop suite: pure Rust, safe, real-time, one window, no cloud.**

  <img alt="Rust 1.95" src="https://img.shields.io/badge/rust-1.95-black?logo=rust&logoColor=white"> <img alt="Windows, macOS and Linux" src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-4a90d9"> <img alt="1244 tests" src="https://img.shields.io/badge/tests-1244-brightgreen">


`vn-core` is the upstream of [`vn-finance`](https://github.com/vecnode/vn-finance),
[`vn-ranger`](https://github.com/vecnode/vn-ranger),
[`vn-personal`](https://github.com/vecnode/vn-personal) and
[`vn-launcher`](https://github.com/vecnode/vn-launcher). 

It is two things:

1. **sixteen crates** — the foundation an application in the suite builds on;
2. **one reference application** — `vn-core-demo`, a complete desktop app that exercises
   every shared capability and is the template a new `vn-*` application starts from. It is
   also the product the ported pages run in: sixteen screens over the same chrome, the
   worker that fills them and the host half that reads the machine.


## The crates

| Crate | What it is | Depends on |
| --- | --- | --- |
| **`vn-core`** | Pure, clock-free primitives: civil time, human sizes, `Load`, jobs, notices, log-line classification, debounce, schedule, target data, release tags. | none |
| **`vn-platform`** | The only crate that touches the machine: folders, atomic JSON files, the single-instance lock, the process runner, the URL/path opener, hashing, a bounded folder walk, a zip unpack (behind the `archive` feature), autostart, PATH detection, a polling watch, a git client, elevation and battery probes, and logging — one writer thread, per-module directives, rotation, a panic hook and `tail`. | `vn-core` |
| **`vn-net`** | The opt-in network half: a bounded HTTP `GET`/`POST`, a verified download and the install pipeline built on it, a TTL response cache, GitHub releases as data, a typed local Ollama client, connectivity facts, and a bounded TCP port scan. Applications that promise "no socket" never depend on it. | `vn-platform` |
| **`vn-doc`** | The document engine: Markdown into blocks, blocks onto pages measured through a caller-supplied `Metrics`, the two bundled Inter faces and JetBrains Mono read from their own tables, the book (cover, contents, numbering, running furniture) and a linear PDF writer with selectable text, bookmarks and link annotations. No file, clock, thread or socket. | `pulldown-cmark`, `harfrust`, `miniz_oxide` |
| **`vn-media`** | The media reader: an HTML player scan that says why a page names nothing, HLS master and media playlists, safe naming and caps, the downloader that writes through a part file, and a bounded `Range` probe with an ISO-BMFF box walk. The socket is a `Fetch` seam the caller implements. | `url` |
| **`vn-docker`** | Docker as data: validated container and image identifiers, one argv per allowed operation (`ps`, `inspect`, `logs`, `stats`, `start`, `stop`, `restart`, `rm`, `rmi`), and total parsers for the CLI's JSON. No `run`, `exec`, `prune` or shell. | `serde_json` |
| **`vn-graph`** | The headless dataflow model and its engine: nodes, typed pins, links, kinds, values, parameters, a deterministic plan, a bounded evaluation and a report — plus a versioned document (`GraphFile`, schema 1) behind an optional `file` feature. One wire per input, fan-out from an output, cycles refused with their path, every budget and id exhaustion a typed error. No UI, no I/O, no clock. | `vn-core`, `serde` (optional) |
| **`vn-audio`** | The pure real-time audio engine: planar blocks, the `Processor` contract, a compiled graph with stable `NodeKey` identity, prepared `GraphPlan` replacement at block boundaries with cut/fade and processor retention, an absolute scheduled-event timeline retained by the engine, block-local processor events, a lossless parameter-target path and target readback, a public deterministic offline render driver, engine-owned parameter descriptors, node latency/tail declarations with compiled path compensation, and a reference chain of `Signal`, `Envelope`, `ChannelStrip`, `Mixer`, `DcBlocker` and `Filter` nodes (`Signal` covers sine, triangle, square, sawtooth, three noise colors and DC/impulse/sweep calibration). `Engine::process` allocates nothing, and the `assert_no_alloc` tests guard single nodes, the full chain, the target path, scheduled events and plan install/fade. No I/O, clock, file, socket or `unsafe`. **MIT.** | none |
| **`vn-audio-io`** | The device layer: cpal output, full-duplex and capture-only streams, bounded input/recording rings with overrun/underrun counters, typed device selection by stable identity with structured metadata and input/output listing, classified stream errors, control-side restart, sample-format conversion, a lock-free scheduled-event queue, the stable-key target table, per-stream timing observations, the optional `alloc-guard` callback wrapper, and live peak, clip, error and overflow diagnostics. It never allocates or locks inside the callback. **MIT.** | `vn-audio`, `cpal`, `rtrb` |
| **`vn-audio-file`** | Bounded WAV playback/recording: an in-crate safe-Rust streaming RIFF/WAVE codec for PCM 8/16/24/32 and IEEE float 32/64, including WAVE_FORMAT_EXTENSIBLE; explicit file adapters behind the `file` feature, playback/recording through `Engine::render_offline`, and bounded live source/sink `Processor`s over SPSC rings behind the `live` feature. Typed limits, errors and non-finite/clamp rules; no file I/O in the render path. **MIT.** | `vn-audio`, optional `rtrb` |
| **`vn-audio-rate`** | The explicit streaming sample-rate adapter: named `Fast`/`Balanced`/`High` profiles through `rubato`, a bit-exact 1:1 bypass, declared latency/tail/flush reporting, caller-owned planar blocks and typed errors. No I/O, no device, no hidden conversion in `vn-audio`. **MIT.** | `rubato` |
| **`vn-pdf`** | A bounded PDF **text** reader: the object graph, object streams and xref streams, the page tree, bounded FlateDecode, `/ToUnicode` and the WinAnsi/MacRoman/Standard encodings with `/Differences`, positioned runs and rows. No renderer. One dependency (`miniz_oxide`), no I/O, no `unsafe`. | `miniz_oxide` |
| **`vn-signature`** | Body signatures as data: the hex vocabulary under a `Limits`, a match under a `Budget`, and `.ndb` lines that report their bad lines instead of disabling the library. No I/O, no `unsafe`. | `vn-core` |
| **`vn-binary`** | The shape of an executable from its header: format, sections, writable-and-executable count, imports, entropy and appended bytes, with an import hash for a family. | `object` |
| **`vn-ui`** | The egui kit: a 30-token palette with two modes, the widget vocabulary, painter-drawn icons, embedded Inter and JetBrains Mono, the modal surface, the suite crystal, line, bar and sparkline charts, a painter for a laid-out document (`document`: `Paper` measures through the installed fonts, `draw` paints a page), and the node canvas (`nodes`): pan and zoom, typed pins, wires, palette, inspector, outline and undo. | `egui`, `vn-doc`, `vn-graph` |
| **`vn-ui-test`** | A headless egui harness: draw a page without a window and assert what text was painted where. | `egui` |
| **`vn-shell`** | The eframe shell: launch sequence, top bar, rail, page header, notice, keyboard map, preferences, job board, and the window geometry that survives a restart. Generic over the application's screens and actions. | `vn-ui`, `eframe` |
| **`vn-sys`** | One snapshot of the machine: OS, architecture, hostname, cores, memory, uptime — read once, not once per field — and the device inventory (`devices`): the `pnputil` and `lsusb` parsers, typed rows and grouping, and `inventory()` through the suite's runner. | `vn-core`, `vn-platform` |

The dependency law is one-way and enforced by `cargo xtask audit`:

```
vn-core  ←  vn-platform  ←  vn-shell  ←  application
   ↑             ↑             ↑
   ├── vn-net    └── vn-ui ────┘
   └── vn-sys

vn-pdf  (bytes → pages; only miniz_oxide — no vn-* dependency)
vn-doc  (Markdown → pages → bytes; only pulldown-cmark, harfrust and miniz_oxide)
vn-media  (a link → a file; only url — the socket is a Fetch seam)
vn-docker  (strings → an argv; only serde_json — no vn-* dependency)
vn-graph  (a graph → values; only vn-core)
vn-signature  (a database → signatures; only vn-core, for Problems)
vn-binary  (a header → structure; only object)
vn-audio  (blocks → a prepared render plan; no vn-* dependency, no I/O)
vn-audio-io  (a prepared engine → a running cpal stream; vn-audio, cpal, rtrb)
```

## What an application supplies

A new `vn-*` application writes its domain, its pages and this:

```rust
// branding.rs — the entire visual customisation
pub const BRAND: Brand = Brand {
    name: "vn-finance",
    tagline: "A local tax assistant for the self-employed.",
    accent: Accent::TEAL,
    mark: Mark::TEAL,
    geometry: Geometry::SPACIOUS,
};

// screen.rs — navigation as data
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Screen { Overview, Ledger, Settings }

impl vn_shell::screen::Screen for Screen {
    const ALL: &'static [Self] = &[Self::Overview, Self::Ledger, Self::Settings];
    fn slug(self) -> &'static str { /* stable, untranslated */ }
    fn label(self) -> &'static str { /* the rail */ }
    fn subtitle(self) -> &'static str { /* the page header */ }
    fn icon(self) -> Icon { /* painter-drawn */ }
}
```

Everything else — the rail, the page header, the notice, the theme switch, the title-bar palette repair, the keyboard map, the job board, the preferences file, the logger, the window icon — comes from the crates. [`apps/vn-core-demo/src/main.rs`](apps/vn-core-demo/src/main.rs)
is the launch sequence to copy.

## Using it downstream

Depend on an exact tag, never a branch:

```toml
[workspace.dependencies]
vn-core     = { git = "https://github.com/vecnode/vn-core", tag = "v0.4.9", package = "vn-core" }
vn-doc      = { git = "https://github.com/vecnode/vn-core", tag = "v0.4.9", package = "vn-doc" }
vn-media    = { git = "https://github.com/vecnode/vn-core", tag = "v0.4.9", package = "vn-media" }
vn-net      = { git = "https://github.com/vecnode/vn-core", tag = "v0.4.9", package = "vn-net" }
vn-platform = { git = "https://github.com/vecnode/vn-core", tag = "v0.4.9", package = "vn-platform" }
vn-ui       = { git = "https://github.com/vecnode/vn-core", tag = "v0.4.9", package = "vn-ui" }
vn-shell    = { git = "https://github.com/vecnode/vn-core", tag = "v0.4.9", package = "vn-shell" }
```

## Running it

```bash
cargo run                    # the reference application (debug)
cargo run --release          # the reference application (release)
cargo test --workspace       # the suite's tests
cargo xtask ci               # the gate CI runs: fmt, clippy, tests, audits
cargo xtask dist             # build and package dist/vn-core-demo-<version>-<os>-<arch>.zip
cargo doc --open             # the API documentation
```

`cargo xtask` runs with the `ci` profile where it matters: dependencies unoptimised, line
tables only, no incremental artefacts — which is what keeps a cold gate at minutes rather
than tens of minutes.

## What is guaranteed

- **The core is independent.** No crate under `crates/` depends on the reference
  application, and `cargo xtask audit` proves it with `cargo tree` for every crate. The
  example implements the interfaces; it does not define them.
- **No `unsafe` in our code.** `unsafe_code = "forbid"` in every crate, plus a textual
  audit over all sources. The audio device layer's FFI lives inside `cpal`, behind its safe
  API; that is what makes sound possible without the workspace writing `unsafe`.
- **A render path with no allocator.** `vn-audio` compiles the graph, every scratch buffer and
  the pending event schedule before the stream starts; `Engine::process` and its target and
  schedule paths allocate nothing and tests assert it with `assert_no_alloc`. The callback's
  queue drain, schedule, target and conversion work is under the same guard.
- **One path for live and offline renders.** `Engine::render_offline` drives the same prepared
  graph, schedule and target rules from caller-owned planar buffers. It allocates its block
  scratch once and is not a callback function; direct, split and offline renders are compared
  sample for sample at 44.1, 48 and 96 kHz.
- **An audio stream that opens silent, and a two-voice signal chain.** The Audio page opens the
  device with two voice gates closed; `Tocar sinal` opens both and `Parar sinal` closes them
  without closing the stream. Each voice has a source, an ADSR envelope, gain and pan; a mixer,
  master gain, DC blocker and one-pole/biquad filter follow. A source can change between ten
  shapes — including filtered white, pink and brown noise, DC, impulses and a logarithmic
  sweep — while sounding, through a short crossfade. Its stereo meter shows per-channel peaks,
  a decaying peak hold and a latched clip count; the hold and the latch stay on the control
  side.
- **The engine describes its own parameters.** Each reference node declares names, units,
  ranges, defaults and choice labels in `vn-audio`, and the Audio page builds its editors from
  those descriptors rather than duplicating them. The compiled parameter map also drives target
  readback and the control adapter's lossless target slots; an immediate control write no longer
  competes with the scheduled-event queue. A scheduled event names an absolute frame and is retained
  until its block, so a block or callback boundary does not lose a future event. The audio tests
  measure the engine, not just its types: harmonic and alias power, noise slopes, filter
  cutoff/stopband responses at 44.1–96 kHz, pan and mixer laws, ADSR timing, target semantics,
  schedule ordering and an allocation-free full chain.
- **No telemetry, no network by default.** `vn-core`, `vn-platform`, `vn-ui`, `vn-ui-test`,
  `vn-audio`, `vn-audio-io` and `vn-shell` contain no socket. `vn-net` is the only crate that
  opens one, and the audit proves the reference application's dependency graph does not
  contain it.
- **Safe files.** Every write is a temporary file, `sync_all`, rename and directory sync;
  a corrupt settings file is reported and replaced by defaults, never a crash.
- **A download is a file or nothing.** The bytes go to a part file and are hashed as they
  arrive; only a matching digest renames it into place. An archive is unpacked with every
  path, entry and byte budgeted, into a staging folder that is renamed when complete.
- **Safe URLs.** A URL handed to the operating system must use `http`, `https` or
  `mailto` and must contain none of the characters that would become dangerous if a future
  change put the opener through a shell.
- **One window per data folder.** An advisory lock, released by the operating system even
  when the process is killed, plus a wake flag so a second launch raises the first.
- **A window that does not block.** Work goes to the job board; the UI thread only draws.
  A job that panics becomes a reported failure; a cancelled job is cancelled, not failed.
- **A graph that is a library, not a canvas.** `vn-graph` is a pure model and a bounded
  evaluator: typed pins, one wire per input, fan-out, cycles refused with their path, a
  deterministic plan, a report and a budget. The reference application's Graph page is the
  first consumer, and it exercises every control without a line of I/O in the crate.

## Releases

A `v*` tag publishes **one archive that runs on every operating system**:
`vn-core-<version>-universal.zip`. It is the tagged source tree with `run.sh` and
`run.bat`; unpack it and the launcher builds and starts the reference application with
cargo. There is no installer and no signing.


## Documentation

| Document | What it answers |
| --- | --- |
| [`docs/PLAN.md`](docs/PLAN.md) | what this repository is, the survey behind it, and the architecture |
| [`docs/PLAN-NODES.md`](docs/PLAN-NODES.md) | the current wave: the graph model, the canvas and the Graph screen |
| [`docs/AUDIO.md`](docs/AUDIO.md) | the audio engine's contract, evidence, A0–A6 plan, dependencies, delivered signal chain and non-goals |
| [`docs/AUDIO-CONTROL.md`](docs/AUDIO-CONTROL.md) | the A1 contract for absolute time, scheduled events, final targets, readback, reset and the offline driver |
| [`docs/AUDIO-A2.md`](docs/AUDIO-A2.md) | the A2 plan for graph replacement, stable identity, state, latency, tails and compensation |
| [`docs/AUDIO-A3.md`](docs/AUDIO-A3.md) | the A3 device-truth contract, delivered slices, solution summary, device runbook and the open hardware rows |
| [`docs/AUDIO-A4.md`](docs/AUDIO-A4.md) | the delivered A4 file/rate adapters: bounded WAV, live file rings, explicit resampling, evidence and limits |
| [`docs/AUDIO-PLATFORM.md`](docs/AUDIO-PLATFORM.md) | the Windows/macOS/Linux backend order, cpal audit and work after A2 |
| [`docs/AUDIO-CONFORMANCE.md`](docs/AUDIO-CONFORMANCE.md) | the audio conformance harness, contract check map and current measurement baseline |
| [`docs/AUDIO-DEVICE-PROTOCOL.md`](docs/AUDIO-DEVICE-PROTOCOL.md) | how a real audio device run is made, recorded and judged |
| [`docs/MODULES.md`](docs/MODULES.md) | which downstream module lives here, which is next, and which stays downstream |
| [`docs/DEPENDENCIES.md`](docs/DEPENDENCIES.md) | every dependency, why it stays, and what was removed |
| [`docs/UPSTREAM-CANDIDATES.md`](docs/UPSTREAM-CANDIDATES.md) | what the core should be next: the real-time-safe modules, and the three classes that admit one |
| [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) | the dependency law and each crate's contract |
| [`docs/UI.md`](docs/UI.md) | the design system: brand, palette, type, widgets |
| [`docs/LOG.md`](docs/LOG.md) | the line, the writer, the directives, and how to follow a log from a window or a terminal |
| [`docs/RELEASING.md`](docs/RELEASING.md) | tag → verify → align the four downstream pins |
| [`docs/THIRD-PARTY-NOTICES.md`](docs/THIRD-PARTY-NOTICES.md) | every third-party crate a release resolves, and its licence |
| [`AGENTS.md`](AGENTS.md) | how to work in this repository |
| [`SECURITY.md`](SECURITY.md) | the threat model and how to report a problem |

## License

**GNU Affero General Public License v3.0 or later** (`AGPL-3.0-only` in the SPDX field,
with the "or later" application stated in the notice). Copyright (C) 2026 vecnode.

- [`LICENSE`](LICENSE) is the licence text itself, verbatim and with nothing in front of
  it. [`NOTICE`](NOTICE) carries the copyright line and the application of version 3 or
  later.
- vn-core is **copyleft**. You may run it, study it, change it and share it. A version you
  distribute, or offer to others over a network, must carry its source under the same
  licence. The four applications built on it are under the same licence for the same
  reason: the suite is not to become a closed product on somebody else's bench.
- **The audio crates are MIT.** `vn-audio` and `vn-audio-io` carry their own MIT licence in
  their crate folders so they can be reused without the AGPL; the reference application and
  the rest of the foundation remain AGPL. See [`docs/AUDIO.md`](docs/AUDIO.md).
- **No `unsafe`** in anything this repository writes: `unsafe_code = "forbid"` is in the
  workspace lint table and `cargo xtask audit` checks the sources. Operating-system access
  goes through safe crates; the audio layer's FFI is inside `cpal`.
- **No C compiler in the default build.** The crates and the reference application are
  Rust; the window is `egui`/`eframe` and the audio device calls are `cpal`'s FFI. On Linux
  the baseline audio backend still needs the ALSA development headers and library at build
  time; ASIO, which would need its own SDK and LLVM, is not in the default build.
- **Third-party work keeps its own licence.** The crate tree, with licences, is in
  [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md); the full transitive set is pinned in
  `Cargo.lock` and [`deny.toml`](deny.toml) is the allow-list a `cargo deny check` applies.
  Nothing there is relicensed by the AGPL.
- **The typefaces** are Inter and JetBrains Mono, both under the SIL Open Font License 1.1.
  Their licence texts are in [`assets/fonts`](assets/fonts) and travel with every release
  archive; they are not covered by the AGPL.
- **The mark** — the girdled crystal — is original vecnode work, drawn from the geometry in
  [`crates/vn-ui/src/brand.rs`](crates/vn-ui/src/brand.rs). The geometry is shared with
  vn-launcher, vn-finance and vn-ranger; only the inlay changes.
- [`SECURITY.md`](SECURITY.md) is the threat model and the private reporting route;
  [`CHANGELOG.md`](CHANGELOG.md) is what changed in each release.
