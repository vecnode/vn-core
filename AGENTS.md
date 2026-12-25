# AGENTS.md

Guidance for anyone — human or agent — working in this repository. Read it before making
changes. The architecture is in [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md); the plan
and the survey behind it are in [`docs/PLAN.md`](docs/PLAN.md).

## What this repository is

The shared foundation of the `vn-*` desktop suite, plus one reference application. An
application in the suite depends on these crates by tag and supplies its domain, its pages
and a `Brand`. Nothing domain-specific belongs here.

## Commands (from the repository root)

| Command | Purpose |
| --- | --- |
| `cargo run` | Build and run the reference application |
| `cargo xtask ci` | **The gate.** fmt check, clippy `-D warnings`, tests, docs, audits |
| `cargo test --workspace` | The tests (the application is checked, not tested) |
| `cargo xtask fmt` / `cargo xtask fmt-fix` | Check / apply formatting |
| `cargo xtask lint` | Clippy with warnings denied |
| `cargo xtask audit` | The four audits on their own |
| `cargo xtask dist` | Build and package the release zip into `dist/` |
| `cargo doc --open` | API documentation |

## Layout

```
crates/
  vn-audio/       pure real-time audio engine — blocks, processors, graph, no I/O
  vn-audio-file/  bounded WAV/FLAC codecs and file/live adapters through the engine
  vn-audio-io/    cpal output layer, capture/duplex and the bounded output tap
  vn-audio-rate/  explicit streaming sample-rate adapter with a latency report
  vn-audio-session/ file+rate+device playback composition and latency aggregation
  vn-audio-analysis/ fixed-window control-side spectrum analysis, no I/O or engine FFT
  vn-core/        pure primitives — no I/O, no clock, no threads
  vn-docker/      Docker as data — identifiers, argv, JSON parsers, no I/O
  vn-graph/       the headless dataflow graph — nodes, typed pins, links, no I/O
  vn-platform/    the machine — folders, files, locks, processes, logger
  vn-net/         opt-in HTTP + response cache
  vn-pdf/         bounded PDF text — bytes in, pages out, no I/O
  vn-sys/         one snapshot of the machine (sysinfo)
  vn-ui/          egui kit — theme, widgets, icons, fonts, modal, mark
  vn-installer-ui/ product interface for VST Craft Installer — rack layout, product theme,
                  dialogs and screens; a view/intent boundary (one-consumer exception)
  vn-ui-test/     headless egui harness (dev-dependency)
  vn-shell/       eframe shell — launch, chrome, screens, prefs, jobs
apps/
  vn-core-demo/   the reference application: the template to copy, and the product that
                  runs every crate — sixteen screens, the worker, the host half
assets/fonts/     Inter (x2), JetBrains Mono + OFL licences
docs/             PLAN, PLAN-NODES, AUDIO, ARCHITECTURE, UI, screenshots
xtask/            the repository's own commands
```

## Conventions

- **Formatting**: rustfmt defaults, `max_width = 110`; `cargo xtask fmt` must be clean.
- **Linting**: clippy must be clean. Do not add `#[allow]` without a comment saying why the
  lint is wrong here.
- **Docs**: every public item carries `///`; the crates enable `#![warn(missing_docs)]`.
  Write *why*, not *what* — the code already says what.
- **Errors**: no `unwrap`, `expect` or `panic` in library code (the lints deny them). Return
  a typed error, or degrade to a stated default.
- **Tests**: unit tests live in a `#[cfg(test)] mod tests` at the bottom of the module they
  test, and the crate-level `cfg_attr(test, allow(...))` explains why the panic lints are
  relaxed there. A UI page is tested with `vn-ui-test`, not by a screenshot.
- **Names**: `snake_case` functions, `CamelCase` types. Window strings are plain English
  and lowercase after the first word ("picked file: …"); a downstream application's copy is
  its own and may be in another language.

## Constraints

- **`unsafe_code = "forbid"` stays.** Never introduce `unsafe`, including in a test.
- **The layering stays.** `vn-core`, `vn-ui`, `vn-installer-ui`, `vn-pdf`, `vn-docker`,
  `vn-graph` and `vn-audio` may not name `std::fs`, `std::process`, `std::net` or
  `thread::sleep`; `vn-shell` may not name the first three. `xtask audit` enforces it; do
  not add a check that only the audit would miss. `vn-audio-io` is the only crate that opens
  an audio device; keep `cpal` behind it rather than making the engine depend on it.
- **First-party code carries the workspace licence.** Every workspace crate inherits
  `MIT OR Apache-2.0`; do not add a per-crate copyleft exception, and do not link a
  copyleft-only dependency into the workspace by accident. Third-party code and assets keep
  their own terms, recorded in [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md).
- **An audio render path must not allocate, lock, log or block.** The engine's contract and its
  `assert_no_alloc` test are the check; a processor that can call the allocator, a mutex or a
  file belongs off the audio callback. A device callback is not a place for error recovery:
  count the error and let the control side rebuild.
- **`vn-net` stays separate.** Do not move the HTTP client behind a feature of a crate the
  no-network applications depend on: a disabled optional dependency still appears in
  `Cargo.lock`, and their audits read the graph.
- **egui is pinned suite-wide.** `egui`, `eframe` and the kit move together. A mixed graph
  fails to compile; bump every egui crate in one change and run the gate.
- **`Cargo.lock` is committed.** Regenerate deliberately (`cargo update`) and review the
  diff.
- **Do not add a `build.rs`** unless there is no other way: the current design has none,
  and the window icon is rasterised at runtime from the brand.
- **Do not add platform `#[cfg]` for a feature egui already handles** (theme, window
  decorations). A `#[cfg]` belongs where the operating systems genuinely differ, and its
  comment says which two behaviours it joins.
- **Do not commit secrets, user data, `target/` or `dist/`.**
- **A change that only one downstream application needs belongs in that application**, not
  here. Add a crate only when at least two of them need it, or when a deliberate exception
  is recorded in [`docs/PLAN-NODES.md`](docs/PLAN-NODES.md) §4 and the changelog; `vn-graph`
  is the first such exception, and the audio foundation is the second, recorded in
  [`docs/AUDIO.md`](docs/AUDIO.md). `vn-installer-ui` is the third: the maintainer approved
  it on 2026-12-25 so VST Craft Installer's interface has one upstream owner while `vn-ui`
  stays domain-free. Its boundary is in [`docs/INSTALLER-UI.md`](docs/INSTALLER-UI.md);
  it may name the installer's concepts, but it may not depend on the installer or do I/O.

## Releases

A tag is a release, and a release is only ever made from `main`:

1. Merge the pull request into `main` - **squash or rebase**; the ruleset forbids merge
   commits and requires linear history.
2. Tag `main`'s own commit: `git tag -a vX.Y.Z -m "..."`, then `git push origin vX.Y.Z`.
3. The tag push runs `release.yml` on Ubuntu. It checks the version, changelog section and
   README pin, refuses a tag that is not on `main`, attaches one source zip
   (`X.Y.Z.zip`, titled `X.Y.Z`) and publishes the release. It builds no platform binaries and no
   universal launcher.
4. Reset `dev` to `main` (`git reset --hard origin/main`, push with lease) so the two never
   diverge.

A tag cut on `dev` can never be released: the squash that lands the work produces a new
commit, so the tagged one is not on `main`. That is how 0.3.8 was tagged and withdrawn.

**Only the newest release keeps its custom source zip.** Every tag keeps GitHub's own source
archive and its release notes. `release-assets.yml`, called by `release.yml` with `keep: 1`,
deletes the attached zip from older releases. The workflow is reusable by a downstream
application with its own `keep` value. The pull-request CI runs `cargo xtask ci` on Ubuntu only
to keep Actions minutes low; a platform-specific change needs a local run on that platform
before merge.

## Definition of done

1. `cargo xtask ci` is green (fmt, clippy, tests, audits).
2. New public items have doc comments and, where the behaviour is a rule, a test.
3. A change to a contract (`Brand`, `Screen`, `Chrome`, `Jobs`, `JsonFile`, `Paths`,
   `InstanceGuard`) updates `docs/ARCHITECTURE.md` and, if downstream must act, adds an
   `Upgrading` note to `CHANGELOG.md`.
4. The change is committed to `dev`; `main` is reached by a pull request whose `Gate` check
   is green.
