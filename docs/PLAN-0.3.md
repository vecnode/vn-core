# Plan 0.3 — close the seams, then prove the claims

Status: **executed through C2; 0.3.1 and 0.3.2 are released. 0.3.3 adds `vn_ui::chart` and
0.3.4 adds `vn_shell::geometry`; C3 is pending its spike.**

The four ports answered the question "is the core enough to build on?" — yes. They also left
a precise list of what the core does not do well. This plan is that list, ordered, with a
release for each part. It touches **no downstream repository**: every 0.3.1 item is
source-compatible with the pins at `v0.3.0`, and the later items are additions an
application opts into when it next bumps.

## 1. What the ports exposed

| # | Finding | Evidence |
| --- | --- | --- |
| 1 | Two `Tone` enums with identical variants (`Ok/Warn/Danger/Slate/Na/Accent`), one in `vn-core`, one in `vn-ui` | `notice.rs` vs `widgets.rs`; the launcher wrote `core_tone`, personal wrote `NoticeTone`, both just to convert |
| 2 | The chrome's copy is hard-coded English | `chrome.rs` (theme chip, privacy line, "dismiss"), `meta.rs` (`local only, no telemetry`) — Portuguese applications show English chrome |
| 3 | The modal hard-codes `fechar` | `modal.rs` — an English application keeps its own dialog |
| 4 | No `Chrome::set_screen` | personal, finance and ranger all rebuild the chrome to navigate |
| 5 | The rail is painter-drawn: no labels, no focus, nothing for a screen reader | `chrome.rs::nav` uses `allocate_exact_size` + `painter.text`; `accesskit` is enabled but the rail is invisible to it |
| 6 | The gate does not build docs, a release binary or the MSRV; `cargo doc -D warnings` fails today | `xtask ci` is fmt/lint/test/audit; two rustdoc warnings |
| 7 | No fuzz target, although §10.1 of `UPSTREAM-CANDIDATES.md` makes one an obligation of the parser door | declined (see §5): the deterministic harness in the gate stays |
| 8 | No advisory, licence or semver check | the audits are this repository's own rules |
| 9 | The release note is hand-written and stale ("seven pure-Rust crates") | `release.yml` |
| 10 | No window geometry persistence | `WindowPrefs` is screen + dark |
| 11 | No benchmark or allocation proof for the class-F claims | no `benches/`; one ignored doctest |

## 2. C1 — release 0.3.1, the seam release

Additive at the source level. The current downstream pins keep compiling.

| Item | Shape | Acceptance |
| --- | --- | --- |
| One `Tone` | `vn_ui::widgets` re-exports `vn_core::notice::Tone`; `colours(tone, &Palette)` becomes a free function. `vn-ui` gains a dependency on `vn-core` (pure, no I/O) | the path and variants are unchanged for callers; the chrome's six-arm translation is deleted; a notice can drive a badge with no conversion |
| Chrome labels | `vn_ui::labels::Labels` (theme chip, dismiss, close, privacy, telemetry) with `ENGLISH`; `Chrome::with_labels`; `modal::show_with` | personal can pass Portuguese labels; `Chrome::new` and the English apps are unchanged |
| Modal default | `show` keeps its behaviour (the Portuguese chip) and is **deprecated**; `show_with` is the door | no silent behavioural change; the next pin bump turns the warning into a one-line fix |
| `Chrome::set_screen` | a setter beside `screen_slug` | the three applications can delete their rebuild-on-navigate code |
| `ButtonKind` | `vn_ui::widgets::{ButtonKind, button_with, button_with_full}`: primary, secondary, ghost, danger; optional icon; enabled | the launcher's 140-line `button_impl` dies at its next bump; contrast is asserted per kind in both palettes |
| Docs in the gate | fix the unresolved `vn_net` link and the `crate::download` ambiguity; add `cargo doc --workspace --no-deps` with `RUSTDOCFLAGS=-D warnings` to `ci`; the `Theme` example becomes a real doctest | a broken intra-doc link fails `cargo xtask ci` |

## 3. C2 — release 0.3.2, the proof release

| Item | Why | Acceptance |
| --- | --- | --- |
| `cargo-deny` | the audits check our rules, not CVEs or licence compatibility | `deny.toml`; a workflow on manifest changes; AGPL-compatible allow-list |
| MSRV + release build | `rust-version = 1.95` and the release profile were unchecked | an on-demand MSRV job, and the release build in the release workflow |
| `cargo semver-checks` | 0.3.0 broke exhaustive `Icon` matches; an Upgrading note caught it | an on-demand job, and a gate on the release tag, baselined at the newest tag |
| `xtask release-check` | the stale release body, the README pin, the tag | version == tag, CHANGELOG section present, pins match; the release body comes from the changelog |
| Core third-party notices | the four applications inherit this tree | a generated `THIRD-PARTY-NOTICES.md` |
| Benchmarks + allocation proof | class F is asserted with `Cow` tests only | a counting allocator test for `theme(ctx)`, `elide`, `search`; benches for those and `Window` |
| Accessible chrome | the rail is a picture of a rail | rail rows and top-bar controls are real responses with labels and focus; `Tab`/arrows/Enter; a headless test asserts the focus order |

## 4. C3 — new functionality, admitted only with a second consumer

| Candidate | Consumers today | Verdict |
| --- | --- | --- |
| `vn_net::update` | launcher; personal's `LauncherUpdate` to be verified | spike first; admit only if two live call sites |
| `vn_platform::journal` | ranger | defer until a second application writes one |
| `vn_platform::backup` | finance, personal (not asked by the ports) | measure |
| `vn_ui::chart` | finance, ranger, personal draw by hand | measure |
| `vn_platform::hash` with MD5/SHA-1 | ranger | refuse: new crypto dependencies for one consumer |
| Event-stream watcher, per-path debounce, `.ndb` levels, Authenticode, import-hash prefix | ranger | defer: a grammar or semantic change each |
| `vn_platform::tray` | ranger | defer |

The node graph is not a C3 candidate. It is the next wave (0.4), planned in
[`PLAN-NODES.md`](PLAN-NODES.md), and it is admitted by a deliberate exception to the
two-consumer rule: the demo is the first consumer and the next port is the API review. C3
stays the update spike and a decision; the two do not block each other.

## 5. Rules

1. **No downstream edit in this wave.** A repository bumps when it wants one of these
   features, and its `Upgrading` note names the change.
2. **Additive, or an Upgrading note.** The `Tone` alias and the new functions are source
   compatible; the modal deprecation and any changed signature carry a note.
3. **0.3.x, not 0.4.0.** The line continues to 0.3.9 at most.
4. **Two consumers or an argument.** C3 is the only place a module is added, and a spike
   precedes it.
5. **No fuzz targets.** The parser crates keep the deterministic mutation harness that runs in
   the gate; a nightly libFuzzer workflow was considered and declined, because the scheduled
   CI it needs is not wanted. The harness covers the same bounded-parser class every pull request.
6. **The gate is the gate.** Every item lands through a green pull request into `main`,
   with `dev` aligned afterwards.

## 6. Checkpoints

| # | Checkpoint | Estimate |
| --- | --- | --- |
| C1 | 0.3.1 merged, tagged and archived | done |
| C2 | 0.3.2 merged, tagged and archived | done (0.3.2) |
| C3 | the update spike, then a decision | ~2 days |

## 7. Risks

- **`vn-ui` → `vn-core`** is a new edge. It buys one vocabulary; the alternative is a
  permanent mapper in every application.
- **Accessible chrome** changes the one thing every window draws. The visual change is
  small (rows become buttons); `vn-ui-test` and the headless screenshots are the guard.
- **`cargo-deny` / `semver-checks`** need the network and a baseline tag; they belong in
  PR jobs, never in the offline `xtask ci`.
- **Deprecated `modal::show`** must not be called inside this repository, or the gate fails
  on its own warning.

## 8. After this plan

The node graph and its editor are the next wave: [`PLAN-NODES.md`](PLAN-NODES.md). It is a
new pure crate (`vn-graph`), a module of the kit (`vn-ui::nodes`) and a Graph screen in the
reference application, and it is admitted ahead of a second downstream consumer: the demo is
the first consumer, and the next port is the second proof and the API review. C3 remains the
update spike and a decision, independent of it.

## 9. The 0.3.x additions

Two additive modules landed on the same line, neither in C3:

- **0.3.3 — `vn_ui::chart`**: `LineChart`, `BarChart`, `Sparkline` and `ChartStyle`, bounded
  and drawn from the theme's palette. The reference application's Overview uses all three.
- **0.3.4 — `vn_shell::geometry`**: `WindowGeometry`, `GeometryLimits`, the pure `resolved`
  clamp, `WindowState` and `GeometryPrefs`, with `native_options_with_geometry` at launch.
  `WindowPrefs` is unchanged, so the four downstream struct literals still compile.

Both are additions an application opts into; the next pin bump names them in the changelog.
