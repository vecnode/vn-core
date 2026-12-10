# Porting vn-personal into vn-core

**Status:** done, at 0.4.4. The eight capabilities are in `crates/`; the domain, the World,
the worker, the host half and all fifteen screens are in `apps/vn-core-demo`; the audit checks
the one door; `docs/screenshots/` carries what the window draws; and `vn-personal` is the
four-line pointer, archived at `main` = `934ffb4` with the source tagged `port-source`.

The phases below are kept as the record of how it was done, not as a plan.

**Phase 1, landed:**

| Item | API | Commit |
|---|---|---|
| U1 | `vn_net::stream::{Abort, Endpoint, post_ndjson}` and `ollama::chat_stream` | `a243576` |
| U2 | `vn_net::fetch::{Strict, is_public}` — the `vn_media::Fetch` seam | `7c4fbd5` |
| U3 | `vn_net::connectivity::{survey, Connectivity, Verdict}` | `454f2d9` |
| U4 | `vn_net::github::{OwnerKind, Repository, owner_url, parse_repositories}` | `db7ba33` |
| U5 | `vn_pdf::render::{render, Raster}` behind the `render` feature | `67d2132` |
| U6 | `vn_ui::markdown::{parse, document}` | `06793ff` |
| U7 | `vn_doc::specimen::preview_pages` | `20837f9` |
| U8 | `Chrome`'s rail scrolls; `Drawn::visible` in the harness | `23c3f32` |

**Source:** `vn-personal` at `86a9804`, tag `port-source` — the tree with 126 tests green and the
Markdown half of the chat crate committed. Every module reference below is to that commit.

**What this document is.** A measured survey of both trees, the decisions the port forces, the
module-by-module destination of every piece of this repository, the upstream work that has to
land first, and an ordered set of phases with a way to prove each one. It is written to be
reviewed before a single file moves. When the port starts it becomes
`vn-core/docs/PORT-PERSONAL.md`.

---

## 1. The two trees, measured

Both checkouts are on `dev` beside each other (`~/Desktop/github/vn-personal`, `~/Desktop/github/vn-core`).

| | vn-personal | vn-core |
|---|---|---|
| Version | 0.1.8 (`321d644`, 7 files uncommitted) | 0.4.3 + 3 (`e579786`) |
| Crates | 3 libraries + 1 app | 14 crates + 1 app |
| Rust | 13 793 lines, 126 tests | ~46 000 lines |
| The window | 13 pages, 4 rail groups, Portuguese copy, teal/verdigris brand | 6 screens, 3 rail groups, English copy, azure brand |
| Dependencies | suite `v0.4.3` + hayro, image, pulldown-cmark, rustls (+ RustCrypto provider), webpki-roots, url, anyhow, toml, directories | 8 direct in the app; **no socket** in its graph |

Per crate:

| Crate | Lines | Tests | Kind |
|---|---:|---:|---|
| `vnp-core` | 1 561 | 28 | pure: no I/O, no clock, no thread |
| `vnp-chat` | 774 | 16 | pure: the conversation and the Markdown model |
| `vnp-host` | 3 938 | 43 | the machine (adapters over `vn-platform`, `vn-net`, `vn-sys`, `vn-pdf`, `vn-doc`, `vn-media`) |
| `vnp-ui` | 6 014 | 39 | egui pages over `vn_ui` / `vn_shell` |
| `apps/vn-personal` | 1 506 | — | the shell: launch, frame reduction, worker |

Three facts about the current state that shape everything below:

1. **The UI is already the suite's.** `vnp-ui` re-exports `vn_ui::{theme, widgets, icons, fonts, brand}`,
   `Page` already implements `vn_ui::screen::Screen`, and the window is already
   `vn_shell::chrome::Chrome`. The pages depend on the suite, not on a copy of it.
2. **The host is already mostly adapters.** `runner`, `git`, `sys`, `net`, `peripherals`,
   `instance`, `browser` are thin re-exports of `vn_platform` / `vn_net` / `vn_sys`. The parts
   with real substance are `docproc`, `reader`, `media`, `ollama`, `github`, `connectivity`.
3. **The demo is deliberately socket-free, and `xtask audit` enforces it.** `graph_has_no_socket`
   fails the gate if `ureq`, `rustls`, `ring`, `reqwest`, `hyper`, `native-tls`, `openssl` or
   `curl` appears anywhere in `cargo tree -p vn-core-demo`. A demo that downloads media and talks
   to Ollama cannot pass that check as written.

The uncommitted seven files are the Markdown half of the chat crate (`vnp-chat/src/markdown.rs`,
`vnp-ui/src/markdown.rs`, `pulldown-cmark` in `vnp-chat`). They are green (`28 + 16` tests pass);
they should be committed before the port so that the baseline is a commit and not a working tree.

---

## 2. What "port" means here — three different moves

The request is "every page goes onto the demo app, and the pure modules go into the crates". That
is three moves with three different rules, and conflating them is how a foundation becomes a
framework.

| Move | Where it lands | Rule that decides it |
|---|---|---|
| **The pages** (13) | `apps/vn-core-demo/src/pages/` | A page is product copy and product layout. It belongs in an application, and the demo is the suite's application. |
| **The pure modules** | `crates/…` **only when they pass a door**; otherwise the demo's `src/` | `vn-core`'s doors: two consumers and no domain type (the vocabulary door), or a public format with attacker-controlled input (the parser door), and the real-time-safe classes F/P/A. |
| **The world half** | The demo's `src/host/`, minus everything `vn-platform` / `vn-net` / `vn-sys` / `vn-pdf` / `vn-doc` / `vn-media` already own | An application may do I/O; a crate that promises purity may not. Anything the suite already implements is **deleted**, not moved. |

So "my pure crates become core crates" is not automatic. `vnp-core` is mostly *this product's*
domain (the task catalogue, the `[AI]` tag vocabulary, the `portal.json` sidecar, the settings
schema), and `UPSTREAM-CANDIDATES.md` §12.2 has already ruled on one of its pieces: `Load<T>` as a
request state stays downstream. What genuinely belongs upstream is smaller and listed in §5.

---

## 3. Six decisions the port forces

Each is stated with what it buys and what it costs. D1–D3 shape everything else.

### D1 — The demo changes identity: from template to showcase

Today `main.rs` says it "is deliberately small and deliberately complete… what it does not have is
a domain". After the port it has one: documents, downloads, Markdown conversion, Ollama, Zotero,
the network, git, native checks. That is the point — a reference application that exercises every
crate in the suite (including `vn-pdf`, `vn-doc`, `vn-media` and `vn-net`, which no app in this
repository touches today) — but it is a real change of purpose and it has to be written down.

*Buys:* every crate has a real consumer that runs at every launch; the demo catches regressions
`cargo test` cannot; `vn-personal`'s 126 tests and 13 polished pages survive instead of being
archived.

*Costs:* `apps/vn-core-demo` grows from ~2 500 lines to ~9 000 and becomes the largest thing in the
repository; a downstream application can no longer copy the demo wholesale as a minimal template
(it copies `main.rs`'s launch sequence, which does not change); and `AGENTS.md`,
`ARCHITECTURE.md`, `MODULES.md`, `README.md` and `UPSTREAM-CANDIDATES.md` all need a paragraph
saying what the demo is now.

**Alternative considered and rejected:** keep the demo small and add a second app
(`apps/vn-suite`). It preserves the template, but it splits the suite's showcase from its
reference application and doubles the release surface. The request is explicit: one app.

### D2 — One network door: `vn-net`

The demo will download media, probe links, talk to Ollama, check connectivity and list GitHub
repositories. There are two ways to get those sockets:

**(a) Move the capabilities into `vn-net`, and let the demo depend on it.** Then the demo's graph
contains `ureq` and `rustls`, but **only through `vn-net`** — one door, one provider, one place
where an address policy is reviewed. The audit becomes a stronger statement than today's:

> the reference application's graph reaches a socket through `vn-net` and through nothing else.

It is machine-checkable with `cargo tree -p vn-core-demo -i ureq` / `-i rustls`: the immediate
dependent must be `vn-net`.

**(b) Carry `vnp-host`'s own TLS half into the demo.** That keeps `vn-net` out of the demo but puts
a second `rustls` client, a second address policy and a second redirect rule in the repository, and
the audit can only be deleted.

**Recommendation: (a).** It is also the smaller port, because `vnp-host::media` (568 lines) and
`vnp-host::ollama::chat_stream` (~200 lines of hand-written HTTP/1.1) become two additions to
`vn-net` rather than two files to preserve.

*Consequence to accept:* `UPSTREAM-CANDIDATES.md` §12.2 says "`vn-net` cannot be the suite's only
door, and it is not". That sentence stays true — an application that promises no network still does
not depend on it — but §12.1's "vn-net: launcher only" is already stale (this tree's `vnp-host`
depends on it for `scan` and `ollama`) and must be corrected.

### D3 — The rail: sixteen screens do not fit the minimum window

`Chrome::rail` draws one fixed 32 pt row per screen plus a 12/2 pt group heading, with no scroll,
and a 64 pt foot. The demo's brand is `Geometry::SPACIOUS`: minimum 980 × 740, top bar 58.

| Screens | Rows | Group headings | Foot | Rail needs | Rail has at 740 |
|---:|---:|---:|---:|---:|---:|
| 13 (today's product) | 442 | 112 | 64 | ~620 | 682 |
| 15 (proposed) | 510 | 135 | 64 | ~712 | 682 |
| 19 (both apps as they are) | 646 | 135 | 64 | ~845 | 682 |

So even the merged 15 miss the minimum by about 30 pt, 19 are past what a rail should carry at all,
and a sixteenth screen (keeping the demo's widget showroom) makes the gap wider. The rail has to
change either way.

**Recommendation:** two changes, in this order.

1. **Merge the duplicates** (§4): `Log` → `Registo`, `Settings` → `Definições`, `Overview` →
   `Resumo`, `Tasks` → the job-board section of `Tarefas`. That gives 16 screens (or 15 if the
   widget showroom is dropped).
2. **Teach the rail to scroll.** `vn_shell::chrome::rail` wraps its rows in a `ScrollArea` with the
   foot pinned, and a test asserts that every screen of a 40-screen enum is reachable. It is a
   ~20-line change in a crate that already owns the rail, it is the right fix for every downstream
   product, and it avoids raising `window_min` to ~860 for everyone.

*Alternative:* raise the demo's `window_min` to `[980, 860]` and change nothing in `vn-shell`. One
constant, no crate change, but every suite window inherits a taller minimum.

### D4 — Copy language

The 13 pages are Portuguese; the suite, the demo, `Labels::ENGLISH` and every doc are English. The
good news is that the chrome is no longer hard-coded: `vn_ui::labels::Labels` exists (0.4.x) and
`Chrome::with_labels` takes it, so a Portuguese demo is supported without forking the chrome.

**Recommendation:** port the copy as it is, and supply a `Labels::PORTUGUESE` constant to
`vn-shell`. Do not translate 3 900 lines of page code during a port that is already large; a later
pass can translate, when the pages have living render tests to catch a broken layout. If the demo is
to read as the suite's showcase in English, do the translation as its own change **after** the
tests exist, not as part of the move.

### D5 — Settings: the demo's data folder, not `vn/config.toml`

`vnp-host::store` reads and writes `<config_dir>/vn/config.toml`, because the CLI era put it there.
The demo uses `Paths::for_app("vn-core-demo", "VN_CORE")` and `vn_platform::store::JsonFile` for its
preferences. Carrying the legacy path into the demo means the demo writes outside its own folder,
which every `vn-platform` rule says not to do.

**Recommendation:** `AppConfig` becomes `config.json` in the demo's data folder, written through
`JsonFile<AppConfig>` (atomic, bounded, read-only aware). `toml` leaves the dependency list. No
migration: the application is being retired, so there is nobody to migrate — only the person's
muscle memory, and the Settings page shows the new path.

### D6 — Every promoted module needs a record

`vn-core`'s rule is two consumers or a recorded exception (`docs/PLAN-NODES.md` §4). Three of the
seven upstream items in §6 have exactly one consumer: the demo.

**Recommendation:** admit them under the precedent already written for `vn-graph` — generic module,
no domain type in the interface, and the demo is a real consumer that runs it every launch — and
record each one in `PLAN-NODES` §4 and in `CHANGELOG.md` in the same change. The alternative is a
demo full of duplicated parsers pretending they are product code.

---

## 4. The screens

Today: 13 product pages + 6 demo screens = 19. Four are duplicates or near-duplicates.

| # | Target screen | Group | From | What it reads | Notes |
|---:|---|---|---|---|---|
| 1 | **Resumo** | Geral | product `home.rs` | library, downloads, models, system, output, paths | The demo's `Overview` charts/KPIs survive as sections; the widget showroom becomes this page |
| 2 | **Atividade** | Geral | product `home.rs` | output, jobs | filters by text and severity, follow tail |
| 3 | **Documentos** | Aplicações | product `apps.rs` | library, reader | list + PDF reader (text and rendered page) |
| 4 | **Transferências** | Aplicações | product `apps.rs` | downloads, download, probe | Desktop outputs + the link inspector |
| 5 | **Processar** | Aplicações | product `apps.rs` | docproc, prompt | Markdown → PDF, with the layout preview |
| 6 | **IA** | Ferramentas | product `ollama.rs` | ai, settings | models, pull, streaming chat, Markdown transcript |
| 7 | **Bibliografia** | Ferramentas | product `tools.rs` | bib | Zotero state and the `.bib` (read-only today) |
| 8 | **Rede** | Ferramentas | product `tools.rs` | net | scan, internet check, adapters/DNS/probes |
| 9 | **Sistema** | Ferramentas | product `tools.rs` | system, git, dependencies, peripherals | facts, git repos, native checks' results |
| 10 | **Tarefas** | Ferramentas | product `tools.rs` + demo `tasks` | tasks, jobs | the native-check catalogue **and** the job board rows |
| 11 | **Grafo** | Suite | demo `pages.rs` | `GraphSession` | the `vn-graph` worksheet |
| 12 | **Tela** | Suite | demo `canvas_page.rs` | `GraphSession` | the same graph, drawn and edited |
| 13 | **Registo** | Apoio | product `Window::logs` | `vn_shell::logs::Logs` | replaces the demo's `Log`; identical source |
| 14 | **Definições** | Apoio | product `support.rs` + demo `settings` | settings, paths | theme, Ollama, git root, folders, geometry, palette |
| 15 | **Sobre** | Apoio | product `support.rs` | version, brand | what it does and never does |

15 screens, 5 groups, or 16 if the demo's kit showroom is kept as its own screen (recommended only
if the rail scrolls; see D3). The four retirements are `Log` (same crate, same drawing as
`Registo`), `Settings` (a subset of `Definições`), `Overview` (superseded by `Resumo`, whose KPIs
and cards are the same widgets) and `Tasks` (folded into `Tarefas`, keeping the start/fail/scan
buttons as the job board's demonstration).

---

## 5. Every module and where it goes

`F`/`P`/`A` are `UPSTREAM-CANDIDATES.md` §3's real-time-safe classes: frame, poll, action.

### `vnp-core` — 1 561 lines, pure

| Module | Lines | Destination | Why |
|---|---:|---|---|
| `settings.rs` | 474 | **demo** `src/settings.rs` | The product's config schema (Ollama host, doc knobs, git root, Zotero). `DocConfig` wraps `vn_doc::ConvertOptions`, so it already speaks the suite's types. |
| `state.rs` | 280 | **demo** `src/world.rs` | `Load<T>` stays downstream by decision (§12.2 of the upstream doc). `SysFacts`/`AiStatus`/`ModelInfo` are the page's shape of `vn_sys::Facts` and `vn_net::ollama::Model` — adapters, not a shared type. |
| `net.rs` | 294 | **`vn-net::connectivity`** | A connectivity *report* (adapters, DNS, probes, verdicts) plus `parse_greppable`. The suite's `connectivity` is 93 lines of `bool`; this is the shape a Network page needs, and it names no product. |
| `library.rs` | 108 | **demo** `src/library.rs` | `library/.portal/portal.json` is this product's sidecar format. |
| `tasks.rs` | 94 | **demo** `src/tasks.rs` | The catalogue of native checks is the product's, and the checks themselves are product modules. |
| `tag.rs` | 88 | **demo** `src/tag.rs` | `[AI]`/`[BIB]` are the product's words; §12.2 already ruled this way. |
| `dependencies.rs` | 131 | **demo** | A list of programs this product needs, probed with `vn_platform::detect`. |
| `docproc.rs` | 47 | **demo** | `ConvertReport`/`FolderPrompt` are about a *job*, not a document. |
| `downloads.rs` | 26 | **delete** | `vn_media::naming` already answers "is this a media extension", with the same list and a tested rule. Confirm and remove, rather than keep a second answer. |

### `vnp-chat` — 774 lines, pure

| Module | Lines | Destination | Why |
|---|---:|---|---|
| `lib.rs` (`Chat`, `Delta`, `Stream`) | 229 | **demo** `src/chat.rs` | One consumer today; it is the reducer a page draws from. If a second application grows a chat, it moves to `vn-net::ollama` in one piece. |
| `markdown.rs` (model + parser) | 545 | **`vn-ui::markdown`** | The strongest promotion in the port: parsing an answer into blocks and drawing each block is *the code a frame runs*, it names no domain, and the suite's kit is where a page's text drawing belongs. `vn-ui` gains `pulldown-cmark` (already in the graph through `vn-doc`). |

### `vnp-host` — 3 938 lines, the world

| Module | Lines | Destination | Why |
|---|---:|---|---|
| `ollama.rs` | 639 | **split**: `chat_stream` + NDJSON parse + `Stop` → **`vn-net::ollama`**; the loopback policy and the `AiStatus` shape → **demo** | The suite's client cannot abandon a stream, which is exactly what a Stop button needs. ~200 lines of hand-written HTTP/1.1 leave the application. |
| `media.rs` | 568 | **split**: the `vn_media::Fetch` implementation and its address policy → **`vn-net::fetch`**; probe/download orchestration → **demo** | One TLS stack in the repository, one place where "private address" and "redirect" are decided. This is what makes D2 possible. |
| `connectivity.rs` | 132 | **`vn-net::connectivity`** | Moves with `vnp_core::net`. |
| `github.rs` | 250 | **split**: "list a public account's repositories" → **`vn-net::github`**; clone/update orchestration → **demo** | The suite's `github` module reads *releases*; the account listing is a different endpoint and belongs beside it. |
| `reader.rs` | 198 | **split**: the `hayro` rasteriser → **`vn-pdf::render`** (feature `render`, off by default); the `library/`-relative resolution → **demo** | Bytes in, pixels out, bounded — the same posture as `vn-pdf::load`. The path policy stays in the application. |
| `docproc.rs` | 626 | **demo** `src/host/docproc.rs` | Reading files, front matter, decoding pictures, choosing the output folder and the atomic rename. The engine is `vn-doc`; this is glue that needs a disk. |
| `paths.rs` | 265 | **demo** `src/host/paths.rs` | The product's policy: the repository marker folders, `output/` and `downloads/` beside the executable, the config file's location. `expand_tilde`/`under` are already upstream. |
| `store.rs` | 197 | **demo** `src/host/config.rs`, rewritten on `JsonFile` | The atomic write, the writability probe and `now_unix` are `vn_platform::store`'s. What stays is the config file itself (D5). |
| `library.rs` | 155 | **demo** | Walks `library/`, reads sizes and dates. |
| `downloads.rs` | 165 | **demo** | Lists the Desktop outputs. |
| `bib.rs` | 70 | **demo** | Reports the Zotero/`.bib` state; the SQLite reader does not exist yet, and the page says so. |
| `runner.rs`, `instance.rs`, `browser.rs`, `sys.rs`, `git.rs`, `net.rs`, `peripherals.rs`, `tray.rs` | 504 | **delete** | Pure re-exports of `vn_platform` / `vn_net::scan` / `vn_sys`, or a one-line stub. Call the suite directly from the demo. |

### `vnp-ui` — 6 014 lines

| Module | Lines | Destination | Why |
|---|---:|---|---|
| `pages/*` | 3 897 | **demo** `src/pages/*` | Product layout and copy. The signatures change from `(Window, Ui, World)` to `(Ui, &mut State)`, where `State` carries `world`, `window`, `jobs`, `logs`, `paths`, `meta`. |
| `app.rs` | 880 | **demo** `src/app.rs` | Merges with the demo's `DemoApp::frame` — they are the same reduction (badges, status, header tools, `View`, `ShellEvent`s) with different data. |
| `window.rs` (today's `Window`) | ~380 of `app.rs` | **demo** `src/window.rs` | Per-page widget state (filters, composer, conversion options, reader zoom). It is UI state, not data, and a render test builds it with `Default`. |
| `action.rs` | 315 | **demo** `src/actions.rs` | The demo's 7 actions and the product's ~40 become one enum. |
| `world.rs` | 249 | **demo** `src/world.rs` | The `World` the pages draw. |
| `markdown.rs` | 421 | **`vn-ui::markdown`** | The drawing half of the promotion above. It already uses `vn_ui`'s fonts, theme and widgets through re-exports, so this is nearly a copy. |
| `preview.rs` | 192 | **`vn-doc::specimen`** as `preview_pages(options, metrics)`; the call stays in the demo | The two-pass layout (body → contents page numbers → whole document) is deterministic and knows nothing about egui; `vn_ui::document::draw` already draws the result. |
| `look.rs` | 36 | **demo** `src/brand.rs` | The brand value. Whether the demo keeps azure/`vn-core` or adopts teal/`vn-personal` is D1/aesthetic — the code is one constant either way. |

### `apps/vn-personal` — 1 506 lines

| Module | Lines | Destination |
|---|---:|---|
| `worker.rs` | 1 027 | **demo** `src/worker.rs` — unchanged in shape: one action channel in, one event channel out, jobs on their own threads |
| `app.rs` | 292 | **demo** `src/app.rs` — the event → `World` reduction, merged with the demo's frame |
| `main.rs` | 200 | **demo** `src/main.rs` — add `--page`, `--theme`, `--version`, `--diagnose`; keep "no instance lock in `--page` mode" for screenshots |

**Net effect:** about 7 000 lines move into `apps/vn-core-demo`; about 1 600 leave the repository
into `crates/`; about 500 are deleted as duplicates; 126 tests move with their subjects.

---

## 6. Upstream work that must land before the pages can

Each item is a change to this repository's `crates/`, with its own tests, `MODULES.md` row,
`CHANGELOG.md` entry and (for the three with one consumer) the `PLAN-NODES` §4 record. They land
first because a page that is being moved should not be moved twice.

| # | Crate | What | Why now | Acceptance |
|---|---|---|---|---|
| **U1** | `vn-net` | A cancellable streamed POST (`post_lines` with an `Abort` handle that shuts the connection), and `ollama::chat_stream(model, messages, abort, on_delta)` emitting content/thinking/tool deltas and token counts | The Stop button. A token would stop the frame and leave the daemon generating; closing the socket ends the turn. ~200 lines of hand-written HTTP/1.1 leave the app. | Loopback server answers three NDJSON lines then stalls; abort after line two returns `Cancelled`, and the server sees the connection close |
| **U2** | `vn-net` | `fetch::Strict`: the `vn_media::Fetch` implementation with the public-address policy, redirect revalidation and a body cap, over the suite's one `rustls` provider | Makes D2 possible; one address policy in the repository instead of one per product. | Fixtures: a `file:` URL, `127.0.0.1`, a redirect to a private address, a redirect chain of 4, a body past the cap — each refused with its own sentence |
| **U3** | `vn-net` | The connectivity report: `Connectivity`, `Probe`, `Adapter`, `DnsAnswer`, `Verdict`, `parse_greppable` (pure) + `check()` (I/O) | The Network page draws this; the suite's `Reachability` is a tri-state boolean. | Golden test over a captured `ipconfig`/`ip` sample; no live network in CI |
| **U4** | `vn-net` | `github::list_repos(owner, OwnerKind)` beside the existing release reader | The GitHub backup page, and it deletes the app's own JSON walk | A fixture of three repositories and a 404 |
| **U5** | `vn-pdf` | `render(bytes, limits, page, width) -> Raster` behind a `render` feature (off by default), using `hayro` | Any window that shows a PDF needs pixels; `vn-pdf` gains a second consumer without making every application pay for `hayro` | Page 1 of the fixture document at two widths: exact pixel size, non-blank, and a refused page past `Limits` |
| **U6** | `vn-ui` | `markdown`: the block model, the parser and the drawer in one module; `pulldown-cmark` added to the kit | The strongest promotion (class F code the frame runs, no domain type) | The block-model tests move; a `vn-ui-test` draw asserts a heading, a fenced block and a table paint |
| **U7** | `vn-doc` | `specimen::preview_pages(options, metrics)`: the two-pass front-matter/contents/body layout | Removes 190 lines from the demo and the "lay it out twice" knowledge from a page | A fixed `Metrics` lays out the specimen twice and the contents page names the body's page numbers |
| **U8** | `vn-shell` | The rail scrolls; the foot stays pinned; a test walks a 40-screen enum | D3 — 16 screens do not fit 740 pt | Every screen reachable at the minimum window; the foot still paints at the bottom |

U1–U4 are one release of `vn-net`; U5–U7 are one release each of `vn-pdf`, `vn-ui` and `vn-doc`;
U8 is a `vn-shell` patch. `cargo xtask ci` stays green after each.

---

## 7. The demo's target tree

```
apps/vn-core-demo/
├── Cargo.toml                  + vn-net, vn-pdf(render), vn-doc, vn-media, vn-sys, vn-sys, image, url
├── src/
│   ├── main.rs                 launch: paths, log, lock, prefs, brand, eframe  (from both)
│   ├── app.rs                  the frame: events → World, actions → worker      (merged)
│   ├── window.rs               per-page widget state                            (from vnp-ui)
│   ├── world.rs                World, Load, per-page views                      (from vnp-core + vnp-ui)
│   ├── actions.rs              Action                                           (merged)
│   ├── screens.rs              the 15 screens, 5 groups                         (from Page + Demo)
│   ├── brand.rs                the brand constant
│   ├── worker.rs               one thread, action in / event out                 (from vn-personal)
│   ├── chat.rs                 Chat, Delta, Stream                              (from vnp-chat)
│   ├── settings.rs             AppConfig, DocConfig, ZoteroConfig, GitConfig
│   ├── library.rs              portal.json and the document list
│   ├── tasks.rs                the native-check catalogue
│   ├── tag.rs                  the [AI]/[BIB] markers
│   ├── pages/                  fifteen modules, one per screen
│   └── host/                   docproc, paths, config, library, downloads, bib,
│                               ollama (policy), media (orchestration), github (clone), reader
├── fixtures/
│   ├── library/                three tiny PDFs + .portal/portal.json
│   └── zotero/                 references.bib + a citation-key file
└── tests/
    ├── pages.rs                one draw per screen, both themes, four states
    └── worker.rs               the action → event protocol with a fake host
```

`vn-personal`'s `assets/screenshots/` (10 captures) become `docs/screenshots/` in `vn-core`, refreshed
from the demo; the brand's `.svg`/`.png` set and `MANIFEST.toml` go with it if the demo adopts the mark
(§9).

---

## 8. Phases

Estimates are one developer, part-time; ranges, not dates.

### Phase 0 — Freeze the reference (1 day)

- Commit the seven uncommitted files (the chat Markdown half) and tag the tree `v0.1.9` or record
  `321d644` as the port's source commit. Nothing may move from a dirty tree.
- Run `cargo xtask ci` and `cargo test --workspace`; record 126 tests green.
- Copy this document to `vn-core/docs/PORT-PERSONAL.md` and add the source commit to its header.

**Done when:** the source tree is a commit, the gate is green, and the plan is in the target repo.

### Phase 1 — The upstream capabilities, one change each (6–9 days)

U1 → U8 in the order listed. Each is a normal `vn-core` change: tests, docs, changelog, gate.

**Done when:** `vn-core` at the new tag offers a streamed abortable chat, a strict fetch, a
connectivity report, a repository listing, a PDF rasteriser, a Markdown renderer, the two-pass
specimen preview and a scrolling rail — and nothing in `apps/vn-core-demo` has changed yet.

### Phase 2 — The demo's skeleton (4–6 days)

- `world.rs`, `window.rs`, `actions.rs`, `screens.rs`, `worker.rs`, `host/` (copied, not yet wired).
- Merge the two frame loops into one `app.rs`; merge `main.rs`'s launch sequences.
- The six existing screens keep drawing; the rail gains the new groups with placeholder pages.

**Done when:** the demo draws its six screens from the new `State`, `cargo xtask ci` is green, and
the worker answers `RefreshAll` with a real `World`.

### Phase 3 — The pages, cheapest first (12–18 days)

Order chosen so each page only needs capabilities that already landed:
`Atividade` → `Registo` → `Resumo` → `Sistema` → `Tarefas` → `Rede` (U3) → `Bibliografia` →
`Processar` (U7) → `Documentos` (U5) → `Transferências` (U2/U4) → `IA` (U1/U6) → `Definições` →
`Sobre` → the `Suite` group (`Grafo`, `Tela`).

For each page: move the module, adapt the signature, build the four fixture worlds (unavailable,
empty, busy, populated), add a `vn-ui-test` render test per state in both themes, and a screenshot.

**Done when:** fifteen screens draw from fixtures, the 126 tests are green in their new home, and no
page paints past the right edge at 980 pt.

### Phase 4 — Trim the host (3–5 days)

Delete `runner`, `instance`, `browser`, `sys`, `git`, `net`, `peripherals`, `tray`; point every call
at the suite. Replace `media`/`ollama`/`github`/`reader` bodies with thin calls to U1–U5. Rewrite
`config.rs` on `JsonFile` and drop `toml`.

**Done when:** `cargo tree -p vn-core-demo -i ureq` and `-i rustls` show `vn-net` as the only
dependent, and `audit network` asserts exactly that.

### Phase 5 — The gate, the docs, the pictures (4–6 days)

- Rewrite audit item 3 as the one-door rule; add a rail-fit test; add the page render tests to the
  CI profile.
- Update `AGENTS.md`, `ARCHITECTURE.md`, `MODULES.md`, `README.md`, `UPSTREAM-CANDIDATES.md` (§12.1,
  §12.2), `docs/screenshots/`.
- Regenerate `THIRD-PARTY-NOTICES.md` (hayro, image, pulldown-cmark, url are new to the workspace).
- `cargo xtask dist` and run the release zip on a machine with no Ollama, no Docker, no `library/`.

**Done when:** `cargo xtask ci` and `cargo xtask dist` are green, every page says why it is empty,
and the screenshots in the docs are those of the shipped build.

### Phase 6 — This repository becomes a pointer (half a day)

- Replace the tree with the README in §11 (keep `LICENSE`, `NOTICE`).
- Archive the repository on GitHub (recommended over deletion: the tag stays, the history stays,
  and the issues stay readable).
- Move the documents that still describe behaviour — `PDF-ENGINE`, `PDF-FORMATTING`, `TRANSFERS`,
  `UI.md` — to `vn-core/docs/`; delete `PORT-PLAN.md`, `PORT-NOTES.md`, `SUITE-MIGRATION.md`,
  `AGENT-RUNTIME.md`, `mockups/` and `docs/book.toml`.
- Point `vecnode.github.io` and the dotfiles at the demo.

---

## 9. What is deleted, kept, or moves

| Thing | Where it goes |
|---|---|
| 13 pages, `World`, `Window`, worker, `app.rs` | The demo (§5) |
| `vnp-chat::markdown`, `ui::markdown` | `vn-ui::markdown` |
| `vnp_core::net`, `host::connectivity` | `vn-net::connectivity` |
| `host::media`'s fetch, `host::ollama`'s stream, `host::github`'s listing, `host::reader`'s raster | `vn-net`, `vn-pdf` |
| `host::{runner, git, sys, net, peripherals, instance, browser, tray}` | Deleted — the suite owns them |
| `vnp_core::downloads` | Deleted if `vn_media::naming` covers it (verify first) |
| `library/` (the real PDFs), `zotero/references.bib` | Not committed anywhere: fixtures replace them (3 tiny PDFs, one `.bib`) |
| `assets/logo/` (crystal + MANIFEST) | `vn-core/assets/` if the demo keeps the mark; otherwise `vn-core/docs/` for the archive |
| `assets/screenshots/` (10 captures) | `vn-core/docs/screenshots/`, refreshed from the demo |
| `assets/fonts/` | Deleted — identical files already in `vn-core/assets/fonts/` |
| `docs/{PORT-PLAN,PORT-NOTES,SUITE-MIGRATION,AGENT-RUNTIME}.md`, `mockups/`, `docs/book.toml` | Deleted with the repository |
| `docs/{PDF-ENGINE,PDF-FORMATTING,TRANSFERS,UI}.md` | `vn-core/docs/` — they describe behaviour the demo still has |
| `.github/workflows/*` | Deleted — `vn-core` releases the binary from here on |
| `xtask/` (this repository's) | Deleted — `cargo xtask ci` in `vn-core` is the gate |

---

## 10. Risks, in order of damage

1. **The demo loses its purpose as a template.** Its `main.rs` promises a small, complete app a
   downstream copies. After the port it is a product. *Mitigation:* the launch sequence does not
   change, so it stays the copyable part; say so in `AGENTS.md`, and say what the demo is now.
2. **The audit tells the truth less well.** "No socket" becomes "one door". *Mitigation:* the new
   rule is stronger and machine-checkable (`cargo tree -i`), and it is stated in the audit's own
   output line, not only in a doc.
3. **CI grows.** `hayro`, `image`, `pulldown-cmark`, `url` and two more suite crates join the demo's
   graph, and `cargo xtask ci` builds the demo. *Mitigation:* measure it in Phase 2 before the pages
   land; the `ci` profile already builds dependencies unoptimised, and `render` is a feature that
   the tests can leave off.
4. **The port stalls half-moved.** Two apps, both drawing, neither finished. *Mitigation:* Phase 3's
   order is one page per commit, and the old tree stays runnable until Phase 6 — no big-bang merge.
5. **History.** 13 793 lines arrive without their commits. *Mitigation:* one port commit per module,
   each naming the source commit and file, plus `docs/PORT-PERSONAL.md` recording `321d644`.
6. **Copy and identity drift.** Portuguese pages, English chrome and docs, an azure demo. *Mitigation:*
   D4 (port the copy, `Labels::PORTUGUESE`), and one decision on the brand recorded in `brand.rs`.
7. **Sixteen pages, one rail.** D3; and the rail-foot test that `vn-personal` had must move with it.
8. **`Load<T>` and other "obviously generic" types get pulled upstream by accident.** §12.2 already
   decided against it; the plan keeps them in the demo. *Mitigation:* the module table is the
   contract; a type that moves anyway needs its own §4 record.

---

## 11. The end state of this repository

Four lines and a licence:

```markdown
# vn-personal

Retired. The window, its thirteen pages and its pure modules now live in
[vecnode/vn-core](https://github.com/vecnode/vn-core): the pages in `apps/vn-core-demo`,
the modules in `crates/`. The last release here is v0.1.8.
```

Archived, not deleted: the tag and its binaries stay downloadable, the issues stay readable, and
the commit the port came from stays addressable.

---

## 12. Questions to settle before Phase 1

1. **D1** — one app (recommended) or a second app beside the demo? If one, the demo's description,
   docs and release notes change in the same PR.
2. **D2** — one network door through `vn-net` (recommended), or carry the app's own TLS half?
3. **D3** — teach the rail to scroll (recommended), or raise the demo's minimum window height?
4. **D4** — port the Portuguese copy as it is (recommended), or translate the pages to English as
   part of the move?
5. **D5** — the demo's data folder with `config.json` (recommended), or keep reading
   `vn/config.toml`?
6. **The brand** — does the demo stay `vn-core` + azure, or become `vn-personal` + teal? The first
   keeps the repository's identity; the second keeps the product's. Either is one constant and one
   icon file.
7. **Archive** the repository after the port (recommended), or delete it?
