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

1. **six crates** — the foundation an application in the suite builds on;
2. **one reference application** — `vn-core-demo`, a small but complete desktop app that
   exercises every shared capability and is the template a new `vn-*` application starts
   from.

![The reference application, overview](docs/screenshots/overview.png)

## The crates

| Crate | What it is | Depends on |
| --- | --- | --- |
| **`vn-core`** | Pure, clock-free primitives: civil time, human sizes, `Load`, jobs, notices, log-line classification, debounce, schedule, target data, release tags. | `serde` |
| **`vn-platform`** | The only crate that touches the machine: folders, atomic JSON files, the single-instance lock, the process runner, the URL/path opener, hashing, logging. | `vn-core` |
| **`vn-net`** | The opt-in network half: a bounded HTTP `GET` and a TTL response cache. Applications that promise "no socket" never depend on it. | `vn-platform` |
| **`vn-ui`** | The egui kit: a 30-token palette with two modes, the widget vocabulary, painter-drawn icons, embedded Inter and JetBrains Mono, the modal surface, the suite crystal. | `vn-core`, `egui` |
| **`vn-ui-test`** | A headless egui harness: draw a page without a window and assert what text was painted where. | `egui` |
| **`vn-shell`** | The eframe shell: launch sequence, top bar, rail, page header, notice, keyboard map, preferences, job board. Generic over the application's screens and actions. | `vn-ui`, `eframe` |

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

![The job board: background work with a progress line and an outcome](docs/screenshots/tasks-running.png)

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

Everything else — the rail, the page header, the notice, the theme switch, the title-bar
palette repair, the keyboard map, the job board, the preferences file, the logger, the
window icon — comes from the crates. [`apps/vn-core-demo/src/main.rs`](apps/vn-core-demo/src/main.rs)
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

All six crates are versioned together: a graph of `vn-ui 0.1` and `vn-shell 0.2` is a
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

- **Pure Rust, no `unsafe`.** `unsafe_code = "forbid"` in every crate, plus a textual
  audit over all sources.
- **No telemetry, no network by default.** `vn-core`, `vn-platform`, `vn-ui`, `vn-ui-test`
  and `vn-shell` contain no socket. `vn-net` is the only crate that opens one, and the
  audit proves the reference application's dependency graph does not contain it.
- **Safe files.** Every write is a temporary file, `sync_all`, rename and directory sync;
  a corrupt settings file is reported and replaced by defaults, never a crash.
- **Safe URLs.** A URL handed to the operating system must use `http`, `https` or
  `mailto` and must contain no shell metacharacter.
- **One window per data folder.** An advisory lock, released by the operating system even
  when the process is killed, plus a wake flag so a second launch raises the first.
- **A window that does not block.** Work goes to the job board; the UI thread only draws.
  A job that panics becomes a reported failure; a cancelled job is cancelled, not failed.

## Releases

A `v*` tag publishes `vn-core-demo` for Windows x86_64, Linux x86_64 and macOS aarch64 as
one folder zipped whole, plus a source archive and `SHA256SUMS.txt`. There is no installer
and no signing. The archive ships the binary, the licences and the font licences; the
application creates its data folder on first launch.

## Documentation

| Document | What it answers |
| --- | --- |
| [`docs/PLAN.md`](docs/PLAN.md) | what this repository is, the survey behind it, and the architecture |
| [`docs/PORT-PLAN.md`](docs/PORT-PLAN.md) | how each downstream application moves onto it |
| [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) | the dependency law and each crate's contract |
| [`docs/UI.md`](docs/UI.md) | the design system: brand, palette, type, widgets |
| [`AGENTS.md`](AGENTS.md) | how to work in this repository |
| [`SECURITY.md`](SECURITY.md) | the threat model and how to report a problem |

## Licence

GNU Affero General Public License v3.0 **or later** — see [`LICENSE`](LICENSE) and
[`NOTICE`](NOTICE). The fonts are under the SIL Open Font License 1.1; their licences are
in [`assets/fonts`](assets/fonts).
