# vn-core

**The shared core of the `vn-*` desktop suite: pure Rust, safe, real-time, one window, no cloud.**

`vn-core` is the upstream of [`vn-finance`](https://github.com/vecnode/vn-finance),
[`vn-ranger`](https://github.com/vecnode/vn-ranger),
[`vn-personal`](https://github.com/vecnode/vn-personal) and
[`vn-launcher`](https://github.com/vecnode/vn-launcher). Those four applications had
already converged by copying — two of them shared a `widgets.rs` at 98 % line similarity
and a `theme.rs` at 93 %, and all four reimplemented the same single-instance lock, atomic
file write, path policy, process runner, theme, fonts, icons and release workflow. This
repository is that shared foundation, written once, tested once, and versioned once.

It is two things:

1. **seven crates** — the foundation an application in the suite builds on;
2. **one reference application** — `vn-core-demo`, a small but complete desktop app that
   exercises every shared capability and is the template a new `vn-*` application starts
   from.

## The crates

| Crate | What it is | Depends on |
| --- | --- | --- |
| **`vn-core`** | Pure, clock-free primitives: civil time, human sizes, `Load`, jobs, notices, log-line classification, debounce, schedule, target data, release tags. | `serde` |
| **`vn-platform`** | The only crate that touches the machine: folders, atomic JSON files, the single-instance lock, the process runner, the URL/path opener, hashing, logging. | `vn-core` |
| **`vn-net`** | The opt-in network half: a bounded HTTP `GET`/`POST`, a TTL response cache, GitHub releases as data, a typed local Ollama client, and connectivity facts. Applications that promise "no socket" never depend on it. | `vn-platform` |
| **`vn-ui`** | The egui kit: a 30-token palette with two modes, the widget vocabulary, painter-drawn icons, embedded Inter and JetBrains Mono, the modal surface, the suite crystal. | `vn-core`, `egui` |
| **`vn-ui-test`** | A headless egui harness: draw a page without a window and assert what text was painted where. | `egui` |
| **`vn-shell`** | The eframe shell: launch sequence, top bar, rail, page header, notice, keyboard map, preferences, job board. Generic over the application's screens and actions. | `vn-ui`, `eframe` |
| **`vn-sys`** | One snapshot of the machine: OS, architecture, hostname, cores, memory, uptime — read once, not once per field. | `vn-core` |

The dependency law is one-way and enforced by `cargo xtask audit`:

```
vn-core  ←  vn-platform  ←  vn-shell  ←  application
   ↑             ↑             ↑
   └── vn-net    └── vn-ui ────┘
                      ↑
                  vn-ui-test (dev-dependency only)
```

`vn-core` and `vn-ui` may not name the filesystem, a process, a socket or a sleeping
thread; `vn-ui` does not depend on `eframe`, so it can be drawn in a headless test. That is
what makes "pure" and "real-time" checkable rather than aspirational.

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
vn-core     = { git = "https://github.com/vecnode/vn-core", tag = "v0.1.0", package = "vn-core" }
vn-platform = { git = "https://github.com/vecnode/vn-core", tag = "v0.1.0", package = "vn-platform" }
vn-ui       = { git = "https://github.com/vecnode/vn-core", tag = "v0.1.0", package = "vn-ui" }
vn-shell    = { git = "https://github.com/vecnode/vn-core", tag = "v0.1.0", package = "vn-shell" }
```

All seven crates are versioned together: a graph of `vn-ui 0.1` and `vn-shell 0.2` is a
support question nobody should have to answer. `main` is the released line; `dev` is where
the next release is built. The migration procedure per application is in
[`docs/PORT-PLAN.md`](docs/PORT-PLAN.md).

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
- **Pure Rust, no `unsafe`.** `unsafe_code = "forbid"` in every crate, plus a textual
  audit over all sources.
- **No telemetry, no network by default.** `vn-core`, `vn-platform`, `vn-ui`, `vn-ui-test`
  and `vn-shell` contain no socket. `vn-net` is the only crate that opens one, and the
  audit proves the reference application's dependency graph does not contain it.
- **Safe files.** Every write is a temporary file, `sync_all`, rename and directory sync;
  a corrupt settings file is reported and replaced by defaults, never a crash.
- **Safe URLs.** A URL handed to the operating system must use `http`, `https` or
  `mailto` and must contain none of the characters that would become dangerous if a future
  change put the opener through a shell.
- **One window per data folder.** An advisory lock, released by the operating system even
  when the process is killed, plus a wake flag so a second launch raises the first.
- **A window that does not block.** Work goes to the job board; the UI thread only draws.
  A job that panics becomes a reported failure; a cancelled job is cancelled, not failed.

## Releases

A `v*` tag publishes **one archive that runs on every operating system**:
`vn-core-<version>-universal.zip`. It is the tagged source tree with `run.sh` and
`run.bat`; unpack it and the launcher builds and starts the reference application with
cargo. There is no installer and no signing.

The archive is source rather than three binaries because a native executable is linked by
one operating system and cannot run on another — building "one zip for three systems" from
a single job would be either a cross-compilation with an SDK that cannot be redistributed,
or a claim that is not true. What is true is that this tree, these crates and this command
are identical on Windows, Linux and macOS. `cargo xtask dist` still builds a native archive
for the machine it runs on, and a downstream product publishes native builds of its own.

## Documentation

| Document | What it answers |
| --- | --- |
| [`docs/PLAN.md`](docs/PLAN.md) | what this repository is, the survey behind it, and the architecture |
| [`docs/PORT-PLAN.md`](docs/PORT-PLAN.md) | how each downstream application moves onto it |
| [`docs/MODULES.md`](docs/MODULES.md) | which downstream module lives here, which is next, and which stays downstream |
| [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) | the dependency law and each crate's contract |
| [`docs/UI.md`](docs/UI.md) | the design system: brand, palette, type, widgets |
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
- **No `unsafe`** in anything this repository writes: `unsafe_code = "forbid"` is in the
  workspace lint table and `cargo xtask audit` checks the sources. Operating-system access
  goes through safe crates.
- **No C build dependency** in the default build. The crates and the reference application
  are Rust; the window is `egui`/`eframe`, the cryptography is `ring`, and no C or C++
  compiler is needed to build on a supported platform.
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
