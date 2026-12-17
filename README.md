# vn-core

OSS cross-platform pure Rust application template.

**The shared core of the `vn-*` desktop suite: pure Rust, safe, real-time, one window, no cloud.**

  <img alt="Rust 1.95" src="https://img.shields.io/badge/rust-1.95-black?logo=rust&logoColor=white"> <img alt="Windows, macOS and Linux" src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-4a90d9"> <img alt="1551 tests" src="https://img.shields.io/badge/tests-1551-brightgreen">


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

Depend on an exact tag, never a branch. The snippet below is the 0.5.6 release-candidate
wiring; until `v0.5.6` is published, use the latest released tag `v0.5.5`:

```toml
[workspace.dependencies]
vn-core     = { git = "https://github.com/vecnode/vn-core", tag = "v0.5.6", package = "vn-core" }
vn-doc      = { git = "https://github.com/vecnode/vn-core", tag = "v0.5.6", package = "vn-doc" }
vn-media    = { git = "https://github.com/vecnode/vn-core", tag = "v0.5.6", package = "vn-media" }
vn-net      = { git = "https://github.com/vecnode/vn-core", tag = "v0.5.6", package = "vn-net" }
vn-platform = { git = "https://github.com/vecnode/vn-core", tag = "v0.5.6", package = "vn-platform" }
vn-ui       = { git = "https://github.com/vecnode/vn-core", tag = "v0.5.6", package = "vn-ui" }
vn-shell    = { git = "https://github.com/vecnode/vn-core", tag = "v0.5.6", package = "vn-shell" }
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

The all-features workspace suite is **1,490 tests** — 1,381 unit, 103 integration and 6
doctests. The default workspace run is 1,486; the feature-gated tests account for the
difference.

| Category | Tests |
| --- | ---: |
| Audio engine | 265 |
| Audio device | 48 |
| Audio file, rate and session | 34 |
| Audio analysis | 14 |
| Core primitives | 252 |
| Documents and parsers | 200 |
| Graph | 77 |
| Network and media | 125 |
| Platform and system | 110 |
| Shell and reference app | 191 |
| UI kit and headless | 174 |
| **Total** | **1,490** |

The full inventory, per-crate breakdown and improvement targets are in
[`docs/TESTS.md`](docs/TESTS.md).

## Releases

A `v*` tag publishes **one source zip**: `vn-core-<version>.zip`. It is the tagged repository
tree; GitHub also keeps its own `Source code (zip)` and `(tar.gz)`. There is no installer, no
platform binary and no signing. Only the newest release keeps its attached zip.


## Documentation

| Document | What it answers |
| --- | --- |
| [`docs/PLAN.md`](docs/PLAN.md) | what this repository is, the survey behind it, and the architecture |
| [`docs/PLAN-NODES.md`](docs/PLAN-NODES.md) | the current wave: the graph model, the canvas and the Graph screen |
| [`docs/AUDIO.md`](docs/AUDIO.md) | the audio foundation's current contract: crates and licences, the engine, devices, tests, limits and non-goals |
| [`docs/AUDIO-CONTROL.md`](docs/AUDIO-CONTROL.md) | the timing and control contract: absolute time, scheduled events, final targets, readback, reset and the offline driver |
| [`docs/AUDIO-CONFORMANCE.md`](docs/AUDIO-CONFORMANCE.md) | the audio conformance harness, contract check map and current measurement baseline |
| [`docs/AUDIO-DEVICE-PROTOCOL.md`](docs/AUDIO-DEVICE-PROTOCOL.md) | how a real audio device run is made, recorded and judged |
| [`docs/AUDIO-UI.md`](docs/AUDIO-UI.md) | the current single-tab Audio page (the Synth surface), the older Signal/Analysis views kept in code, the spectrum implementation and its current limits |
| [`docs/AUDIO-SYNTH.md`](docs/AUDIO-SYNTH.md) | the synthesizer core: voice graph, route-based matrix, effects, patterns, patch documents, tests and current limits |
| [`docs/AUDIO-ROUTING.md`](docs/AUDIO-ROUTING.md) | the live modulation-routing contract (R1–R4, F1/M1 and U1 delivered): route model, target/source inventory, patch migration and tests |
| [`docs/AUDIO-HELM.md`](docs/AUDIO-HELM.md) | the Helm reference fixture set, measured pitch/harmonic/filter/envelope/effect deltas, tolerances and known differences |
| [`docs/AUDIO-HELM-PARITY.md`](docs/AUDIO-HELM-PARITY.md) | the remaining Helm **UI** differences, H1–H14 |
| [`docs/AUDIO-HELM-GAPS.md`](docs/AUDIO-HELM-GAPS.md) | the full Helm port gap register for next versions: engine/DSP parity, MIDI, patches, UI interactions, host gaps and verification gaps |
| [`docs/AUDIO-UI-PLAN.md`](docs/AUDIO-UI-PLAN.md) | the remaining Helm-interface plan for the Synth page; delivered phase history is in git and the changelog |
| [`presets/README.md`](presets/README.md) | the 24 original factory Synth patches and how the reference application embeds and lists them |
| [`docs/TESTS.md`](docs/TESTS.md) | the categorized test inventory, counts and improvement targets |
| [`docs/MODULES.md`](docs/MODULES.md) | which downstream module lives here, which is next, and which stays downstream |
| [`docs/DEPENDENCIES.md`](docs/DEPENDENCIES.md) | every dependency, why it stays, and what was removed |
| [`docs/UPSTREAM-CANDIDATES.md`](docs/UPSTREAM-CANDIDATES.md) | what the core should be next: the real-time-safe modules, and the three classes that admit one |
| [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) | the dependency law, each crate's contract, and what the repository guarantees |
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
