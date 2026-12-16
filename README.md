# vn-core

OSS cross-platform pure Rust application template.

**The shared core of the `vn-*` desktop suite: pure Rust, safe, real-time, one window, no cloud.**

  <img alt="Rust 1.95" src="https://img.shields.io/badge/rust-1.95-black?logo=rust&logoColor=white"> <img alt="Windows, macOS and Linux" src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-4a90d9"> <img alt="1455 tests" src="https://img.shields.io/badge/tests-1455-brightgreen">


`vn-core` is the upstream of [`vn-finance`](https://github.com/vecnode/vn-finance),
[`vn-ranger`](https://github.com/vecnode/vn-ranger),
[`vn-personal`](https://github.com/vecnode/vn-personal) and
[`vn-launcher`](https://github.com/vecnode/vn-launcher). 

It is two things:

1. **twenty crates** — the foundation an application in the suite builds on;
2. **one reference application** — `vn-core-demo`, a complete desktop app that exercises
   every shared capability and is the template a new `vn-*` application starts from. It is
   also the product the ported pages run in: sixteen screens over the same chrome, the
   worker that fills them and the host half that reads the machine.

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
vn-core     = { git = "https://github.com/vecnode/vn-core", tag = "v0.5.2", package = "vn-core" }
vn-doc      = { git = "https://github.com/vecnode/vn-core", tag = "v0.5.2", package = "vn-doc" }
vn-media    = { git = "https://github.com/vecnode/vn-core", tag = "v0.5.2", package = "vn-media" }
vn-net      = { git = "https://github.com/vecnode/vn-core", tag = "v0.5.2", package = "vn-net" }
vn-platform = { git = "https://github.com/vecnode/vn-core", tag = "v0.5.2", package = "vn-platform" }
vn-ui       = { git = "https://github.com/vecnode/vn-core", tag = "v0.5.2", package = "vn-ui" }
vn-shell    = { git = "https://github.com/vecnode/vn-core", tag = "v0.5.2", package = "vn-shell" }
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

## Tests

The all-features workspace suite is **1,455 tests** — 1,347 unit, 102 integration and 6
doctests. The default workspace run is 1,451; the feature-gated tests account for the
difference.

| Category | Tests |
| --- | ---: |
| Audio engine | 239 |
| Audio device | 48 |
| Audio file, rate and session | 34 |
| Audio analysis | 14 |
| Core primitives | 252 |
| Documents and parsers | 200 |
| Graph | 77 |
| Network and media | 125 |
| Platform and system | 110 |
| Shell and reference app | 182 |
| UI kit and headless | 174 |
| **Total** | **1,455** |

The full inventory, per-crate breakdown and improvement targets are in
[`docs/TESTS.md`](docs/TESTS.md).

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
  device with two voice gates closed; `Play signal` opens both and `Stop signal` closes them
  without closing the stream. Each voice has a source, an ADSR envelope, gain and pan; a mixer,
  master gain, DC blocker and one-pole/biquad filter follow. A source can change between ten
  shapes — including filtered white, pink and brown noise, DC, impulses and a logarithmic
  sweep — while sounding, through a short crossfade. Its stereo meter shows per-channel peaks,
  a decaying peak hold and a latched clip count; the hold and the latch stay on the control
  side. The A7 synth-core has a fixed-capacity `VoiceAllocator` (note on/off, retrigger,
  stealing, sustain, mono/legato and `Portamento`), an allocation-free `Lfo`, an `OscStack`
  (unison/detune/spread, sub oscillator with shuffle, FM, sync, feedback amount with
  transpose/tune, saturation and twelve band-limited waves including Helm's step and pyramid
  families), a bounded audio-rate `ModulationMatrix` with live signed row-depth parameters and
  `VoiceSignal` sources, the `Distortion`, `Delay`, `Reverb`, `Formant` and `Stutter` master
  effects, a lock-free `ModulationReadback`, and `VoiceBuilder`/`VoiceAtlas` for stable-key
  voice chains with up to three shared LFOs, an optional per-voice LFO, optional
  filter/modulation envelopes, a per-voice filter, a nineteen-row matrix, an optional effects
  chain, gate/frequency events and an optional live readback. The 0.5.2 release adds a
  Helm-shaped **Synth** Audio tab over its own 32-voice prepared graph with a live
  1–32 polyphony limit (default 16): the
  playable `KeyboardView` drives the voice allocator, two shared LFOs plus one per-voice LFO,
  three envelopes, the nineteen-row matrix and the five-node effects chain are live, the
  feedback and aftertouch controls are wired, source chips highlight matrix rows and live
  source meters read the readback, and oscillator, envelope, per-voice filter and effects
  controls broadcast to every voice. The H2 slices add envelope delay/hold/curve with
  draggable ADSR editing, a per-voice filter envelope and modulation envelope, seeded noise, a
  sub-octave choice, two full oscillators with transpose/tune/unison/detune/harmonize,
  bidirectional cross modulation, integrated osc1/osc2/sub/noise levels, 12/24 dB
  low/high/band, blended-pass and low/band/high shelf filters with drive, invertible keytrack
  and envelope depth, and a harmonic/alias profile at 44.1/48/96 kHz. A tempo-synced step
  sequencer feeds matrix row 19, a held-note arpeggiator schedules through the allocator, a
  versioned patch strip saves and loads the Synth controls, and the page has pitch-bend range,
  channel aftertouch, a MIDI/MPE byte parser/router and a MIDI input selector that opens an
  operating-system port on the worker. A Voice · Analysis card traces the selected voice's
  amplitude, filter and modulation envelopes from the lock-free readback, and the bottom row
  splits 50/50 with Voice · Dynamics on the left and the keyboard on the right. The keyboard
  toolbar carries a Hold latch that shares the sustain state. Voice · Dynamics adds the
  polyphony limit, global velocity track and Off/Auto/On portamento type, while the matrix adds
  mod-wheel (CC1), raw-pitch-wheel and per-voice random sources; each LFO, the step sequencer,
  arpeggiator, delay and stutter select Seconds/Tempo/Dotted/Triplets with free or synced
  divisions and retrigger/playhead choices. The Oscillators, Sub, Mixer, Filter, Envelopes,
  LFOs, Modulation, Modulation sources, Feedback, Effects, Time/pattern, Presets, Input,
  Analysis, Voice policy and Tempo sync comparison rows are marked done in
  [`docs/AUDIO-HELM.md`](docs/AUDIO-HELM.md); a
  licensed seed collection of 268 CC-BY 4.0 Helm factory presets lives under
  [`presets/helm`](presets/helm/README.md); section 12 of the Helm study measures what their
  conversion still needs (the modulation targets and route contract, not row capacity).
  A hardware MIDI capture is not part of the automated tests, and plugin hosting is deferred.
  The remaining synthesizer plan is in [`docs/AUDIO-SYNTH.md`](docs/AUDIO-SYNTH.md), and the
  Helm front-end study and gap audit are in [`docs/AUDIO-HELM.md`](docs/AUDIO-HELM.md).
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

A `v*` tag publishes **one source zip**: `vn-core-<version>.zip`. It is the tagged repository
tree; GitHub also keeps its own `Source code (zip)` and `(tar.gz)`. There is no installer, no
platform binary and no signing. Only the newest release keeps its attached zip.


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
| [`docs/AUDIO-UI.md`](docs/AUDIO-UI.md) | the three-tab Audio page, the Synth surface, the spectrum implementation and its limits |
| [`docs/AUDIO-SYNTH.md`](docs/AUDIO-SYNTH.md) | the Helm comparison, the synthesizer-core gaps and the A7 plan |
| [`docs/AUDIO-HELM.md`](docs/AUDIO-HELM.md) | the Helm comparison, visualisations, pure-Rust widget plan, H1 Synth status, H2 progress and the parity notes for the done rows |
| [`docs/AUDIO-REVIEW.md`](docs/AUDIO-REVIEW.md) | the review of the H1 wiring and H2 voice-parity changes, their verification, limits and open parity gaps |
| [`docs/TESTS.md`](docs/TESTS.md) | the categorized test inventory, counts and improvement targets |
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
- **The audio crates are MIT.** `vn-audio`, `vn-audio-analysis`, `vn-audio-file`,
  `vn-audio-io`, `vn-audio-rate` and `vn-audio-session` carry their own MIT licence in their
  crate folders so they can be reused without the AGPL; the reference application and the rest
  of the foundation remain AGPL. See [`docs/AUDIO.md`](docs/AUDIO.md).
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
