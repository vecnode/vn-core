# Changelog

The suite follows a single workspace version: every crate is released together.

## 0.1.0 — the first shared core

The foundation, extracted from the four applications after a file-level survey (see
`docs/PLAN.md`): two of them shared a `widgets.rs` at 98 % line similarity and a `theme.rs`
at 93 %, and all four reimplemented the same platform plumbing.

### Added

- **`vn-core`** — civil time, human sizes, `Load`, the job vocabulary, notices, log-line
  classification, debounce, seeded schedule, `Os`/`Arch`/`Target`, release tags.
- **`vn-platform`** — the folder policy, atomic `JsonFile`, the single-instance guard with
  wake/stop, the process-group runner, the URL/path opener, streaming SHA-256 with a cache,
  and the one logger.
- **`vn-net`** — a bounded HTTP `GET`/`POST` with the platform certificate verifier, a TTL
  response cache, GitHub releases as data (with the one asset that names a target), a
  typed local **Ollama** client, and connectivity facts. Deliberately a separate crate so
  a no-network application keeps its lockfile audit meaningful.
- **`vn-sys`** — one snapshot of the machine (OS, architecture, hostname, cores, memory,
  uptime), separate from `vn-platform` so `sysinfo` is compiled only when it is used.
- **`vn-ui`** — `Brand`/`Accent`/`Mark`/`Geometry`, the 30-token palette in two modes with
  WCAG tests, the widget vocabulary, painter-drawn icons, embedded Inter and JetBrains
  Mono, the modal surface, and the suite crystal with its rasterised window icon.
- **`vn-shell`** — `AppMeta`, `Screen`, `Chrome`, `View`, `Jobs`, `Prefs`, and the launch
  sequence. Generic over an application's screens and actions; the only `eframe` dependency.
- **`vn-ui-test`** — the headless egui harness, replacing four hand-rolled ones.
- **`apps/vn-core-demo`** — the reference application and the template: four screens, a job
  board, a notice, a preferences file, a brand.
- **`xtask`** — `ci`, `fmt`, `fmt-fix`, `lint`, `test`, `doc`, `audit`, `dist`, `version`,
  with four audits: no unsafe, no side effects in the pure crates, no socket in the
  application graph, no mojibake.
- **CI and release** — one fast Linux gate with cross-platform type-checking (cold 5m17s,
  warm 59s), and **one universal archive** per tag: the tagged source tree with `run.sh`
  and `run.bat`, because a native executable cannot be built once and run on three
  operating systems.
- **`docs/MODULES.md`** — the downstream module survey: what lives here, what is next, and
  what stays a product decision.

### Streamlined

- **`vn-core` has no dependencies.** The four applications import its vocabulary; none of
  them should inherit a serialisation or transport crate with it.
- **`vn-ui` depends only on `egui`** — it never needed `vn-core`.
- **`vn-platform` implements its own logger and folder resolution** on `log` and the
  standard library. `env_logger` and `directories` are gone, which removes their transitive
  trees (`anstream`, `anstyle`, `dirs-sys`, …) and makes the policy readable in one file.
- The logger rotates at 8 MiB, keeping one previous file, so a long-running window cannot
  fill a disk.
- **A sixth audit** fails when a crate declares a dependency its source never names. There
  are 29 direct dependencies in the workspace, and every one is used.

### Fixed while extracting

These are real defects found in the copies the extraction replaced:

- A file lock refused by another process was treated as **acquired**, because
  `try_lock_exclusive` reports "held" as `Ok(false)` rather than as an error.
- A job board that pushed the row in `spawn` *and* on the `Started` event drew every job
  twice.
- The title-bar palette repair was keyed to an application-specific context id and a
  `cfg!(windows)`-free comment; it is now one shared id and one message per window.
- `widgets.rs` carried a Portuguese literal ("fechar") in a supposedly domain-free file;
  the strings are parameters now.

### Upgrading

This is the first release; there is nothing to upgrade from. `docs/PORT-PLAN.md` is the
per-application migration procedure.
