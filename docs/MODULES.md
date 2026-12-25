# Modules: what lives here, what should, and what must not

This page answers the question "the applications in the suite already do X — does the core
have it, and should it?". The survey behind it is in [`PLAN.md`](PLAN.md); the rule that
decides every row is the same:

> A module moves into the core when **two** downstream applications need it, and its
> interface can be stated without naming a domain type. One application's need stays in
> that application.

Status values: **here** (implemented and tested in this repository), **next** (the
interface is clear and at least two applications need it; not yet built), **downstream**
(it is a product decision, not a primitive).

## Implemented

| Area | Downstream source | What the core now provides | Crate |
| --- | --- | --- | --- |
| Civil dates, ISO strings | `vnp-core/time.rs`, `vnf-core/dates.rs`, `vnl-core/time.rs` | `time`: Hinnant date arithmetic, ISO formatting, no clock | `vn-core` |
| Human sizes | `vnp-core/system.rs`, `vnr` report formatting | `bytes`: binary units and bounded percentages | `vn-core` |
| Display text | launcher `release.rs::truncate`, finance `receipt.rs::truncate_chars`, ranger's `truncated` flag | `text`: end and middle cuts on a character boundary, one line, display-safe, a home-relative path; borrowed when the value already fits | `vn-core` |
| Search with accents | four hand-written `trim().to_lowercase().contains()` filters | `search`: a folded query, a one-pass scan, and the byte range of the match in the original for a highlight | `vn-core` |
| Colour and contrast | launcher `core/color.rs`, four `theme.rs` copies of luminance/contrast | `color`: `Rgb` with parse, luminance, the WCAG contrast ratio, ink and mix | `vn-core` |
| Age and duration | ranger and launcher `describe_age` (opposite argument order), hand-built "N day(s) ago" | `time`: `Age` with a localisable `AgeUnit`, and `Elapsed` from milliseconds | `vn-core` |
| Bounded history | ranger `Timeline` (cap 500), personal `OutputState` (cap 5 000) and its per-frame `Vec` | `window`: `Window<T>` allocated once, `Ema`, `Rate` | `vn-core` |
| Keyed diff | ranger `diff.rs` (two `HashMap`s per poll), finance `rollover` | `diff`: a merge over key-sorted lists, an index into each side, a cap | `vn-core` |
| CSV export | ranger `timeline::quote` (quoting only), finance export | `csv`: RFC 4180 writer with formula neutralisation or refusal, and a bounded borrowed parser | `vn-core` |
| What a parser could not use | vn-pdf `Problem`, ranger `notes`, launcher's silent skip | `report`: `Problems`, bounded and deduplicated, with a dropped count | `vn-core` |
| ISO timestamps | finance `dates::parse_iso` (date), launcher `time::parse_iso8601` (instant) | `time::parse_iso`: one parser for both shapes, the offset kept, the leniency stated | `vn-core` |
| Glob matching | ranger `pack/evaluate.rs::glob` | `glob`: `*` and `?`, two-pointer, no allocation, no backtracking blow-up | `vn-core` |
| Body signatures | ranger `content/pattern.rs` + `content/ndb.rs` (~30 KB) | `vn-signature`: the hex vocabulary under `Limits`, a match under a `Budget`, `.ndb` lines and a library that reports bad lines through `Problems` | `vn-signature` |
| Executable structure | ranger `native/structs.rs` | `vn-binary`: format, sections, writable-and-executable count, imports, entropy and appended bytes, from the header | `vn-binary` |
| Rule comparison | finance `conditions.rs` (`eq` exact, `ne` absent-is-true), ranger `pack/evaluate.rs` (`eq` folded) | `compare`: `Op`, `Value`, `Kind`, with `Case` and `Missing` as explicit policies, plus `under` | `vn-core` |
| Line logs | finance `read_jsonl`, ranger `journal.rs` (torn tail), personal `append_log` | `lines`: records plus a `Problems` report, with a torn tail distinguished from corruption | `vn-core` |
| Hexadecimal names | ranger `EntryId` (16 hex), finance document names (12 hex) | `hex`: `encode`, `decode`, `is_hex`, `short(digest, n)` | `vn-core` |
| Import hash | ranger `structs.rs::family_hash` | `vn-binary::import_hash` over the names the header lists | `vn-binary` |
| Settings that may be corrupt | `vnp-core/state.rs`, `vnf-store/settings.rs` | `load`: `Load<T>` with missing / loaded / invalid-and-defaults | `vn-core` |
| Background job identity | `vnp-core/state.rs`, `vnr` scan messages | `job`: `JobId`, `JobOutcome`, `Progress`, `JobRow` | `vn-core` |
| Notices | `vnp-core/state.rs`, `vnf` status string | `notice`: one sentence and one tone | `vn-core` |
| Child-process output | `vnp-core/output.rs` | `output`: classify, strip ANSI, split chunks | `vn-core` |
| File-event quiet periods | `vnr-core/watch.rs` | `debounce` | `vn-core` |
| Scheduled intervals | `vnr-core/schedule.rs` | `schedule`: seeded jitter, sleep detection | `vn-core` |
| Platform/asset data | `vnl-core/platform.rs` | `target`: `Os`, `Arch`, `Target`, asset matching | `vn-core` |
| Release tags | `vnl-core/version.rs` | `version`: parse and order, pre-releases included | `vn-core` |
| Per-user folders | `vnf-store/location.rs`, `vnr-native/paths.rs`, `vnp-host/paths.rs` | `paths`: one policy, writable fallback, note | `vn-platform` |
| Atomic JSON files | `vnf-store/atomic.rs`, `vnr-native/store.rs`, `vnp-host/store.rs` | `store::JsonFile`, `write_atomic` | `vn-platform` |
| One window per folder | `vnr-native/instance.rs`, `vnp-host/instance.rs` | `instance`: lock, wake, stop, pid | `vn-platform` |
| Running a process | `vnp-host/runner.rs`, `vnr-native/scan.rs` | `runner`: process groups, streamed lines, cancel | `vn-platform` |
| Opening a URL or a file | `vnp-host/browser.rs`, `vnl-native/launch.rs` | `open`: scheme allow-list, path open, reveal | `vn-platform` |
| Hashing | `vnr-native/hash.rs` | `hash`: streaming SHA-256, size cap, mtime cache | `vn-platform` |
| Safe file walk | three hand-written walkers in finance, personal and ranger | `walk`: depth/entry caps, deterministic order, symlinks recorded and not followed, every problem a skip | `vn-platform` |
| Zip unpack | launcher install, personal downloads | `archive`: path-escape refusal, entry/byte/ratio budgets, staged then renamed | `vn-platform` |
| Download + verify | launcher install, personal downloads | `download`: part file, streamed SHA-256, digest check, rename; `install_zip` as the pipeline | `vn-net` |
| Streaming model answers | `vnp-host/ollama.rs` — a hand-written HTTP/1.1 client, a `Stop` that shuts the socket, an NDJSON parser | `stream`: a `POST` whose answer arrives line by line, with an `Abort` that shuts the socket so a blocked read returns, chunked or close-delimited, capped while reading; `ollama::chat_stream` hands over the deltas and returns the counts | `vn-net` |
| A link a person pasted | `vnp-host/media.rs` — a raw TLS client that resolved once, filtered the addresses and followed redirects itself | `fetch::Strict`: the `vn_media::Fetch` seam, the address policy pinned at the resolver rather than checked before a second lookup, five redirects each re-checked, and `is_public` as the public predicate | `vn-net` |
| Is this machine on the internet? | `vnp-core/net.rs` (the report types) + `vnp-host/connectivity.rs` (three probes, the lookup, the verdict) | `connectivity::survey`: the lookup with its time, three public endpoints, a `Verdict` from the two signals and the traffic totals; the interfaces are pushed by the caller, so `vn-net` stays free of `vn-sys` | `vn-net` |
| An account's repositories | `vnp-host/github.rs` — the two endpoints, a paging loop, a JSON walk | `github::OwnerKind`, `Repository`, `owner_url` and the two parsers: the right endpoint for each kind of owner and a row reader that skips what it cannot use; paging and cloning stay in the application | `vn-net` |
| Drawing a page | `vnp-host/reader.rs` — `hayro`, the width clamp and the white background | `render` (feature): bytes in, a `Raster` out, with the width and the scale clamped before the allocation, and `has_ink` for a caller that must tell blank from broken | `vn-pdf` |
| An answer, drawn | `vnp-chat/markdown.rs` (the block tree) + `vnp-ui/markdown.rs` (the drawing) — two crates for one widget | `markdown`: `parse` into `Block`/`Span`/`Style`, and `document` drawing each block at the page's measure; an unclosed fence is a code block to the end of the input | `vn-ui` |
| A block of code, opened | the transcript had a copy button and no surface for the block itself | `code`: `highlight` (a lexer, not a parser), `view` with a line-number gutter, and `editor` that colours as it is typed; `markdown::document_with` reports the block a reader asked to open | `vn-ui` |
| References from a `.bib` | the Bibliography screen counted `@` lines and refused to open without Zotero | `bib::parse`: entries in any order, nested braces, quoted values, `@comment` skipped, a malformed entry dropped, authors split on `and` | `vn-doc` |
| What a port usually is | `135, 139, 445` on the Network page, with no name | `services`: `service`/`describe` over 43 conventional names, one sentence each, covering every `scan::COMMON_PORTS` entry | `vn-net` |
| What a template will print | `vnp-ui/preview.rs` — the two-pass layout, with egui's fonts baked in | `specimen::preview_pages(options, metrics)`: the body laid out once for the contents' page numbers, then the whole document; the metrics are the caller's, so the preview and the PDF share one layout | `vn-doc` |
| The file a person is converting | the preview could only show a specimen | `preview::pages(markdown, title, options, metrics)`: the cover, the title and the body composed by the same code as the PDF, with the blocks the page draws; the specimen is one caller of the same composition | `vn-doc` |
| Conversations that survive a restart | the chat lived only in memory | `SessionFile`: sessions, the current one, a title from the first question and the counts; `store::write_atomic`; a tolerant reader that leaves a damaged file alone | `apps/vn-core-demo` |
| A prompt inside the window | every turn was sent, and Ollama truncated silently | `context::fit`: the declared window (`ModelShow::context_length`) capped at 32 768, a reservation for the answer, the newest turns that fit and the count left out; `num_ctx` asks the server for the same window | `apps/vn-core-demo`, `vn-net` |
| Docker CLI | `vnp-core/docker.rs` argv, `vnp-host/docker.rs` execution | `vn-docker`: validated ids, one argv per operation, total parsers; `vn-platform::docker` executes it with a deadline and a cap | `vn-docker`, `vn-platform` |
| PDF text (P1–P4) | `vnf-core/pdf.rs` (1,613 lines, unbounded inflate) | `load(bytes, &Limits)`: objects, object streams, xref streams, `/Prev`, indirect `/Length`, bounded FlateDecode, `/ToUnicode`, WinAnsi/MacRoman/Standard + `/Differences`, rows, and a deterministic fuzz harness in the gate | `vn-pdf` |
| Autostart | per-OS builders in vn-ranger | `autostart`: LaunchAgent plist, `.desktop` and Startup `.cmd` built without I/O; atomic install; remove by name | `vn-platform` |
| Detect a program on PATH | vn-launcher's lookup | `detect`: absolute entries only, `PATHEXT` on Windows, a name with a separator refused | `vn-platform` |
| Watch a folder | vn-ranger's `notify` wrapper | `watch`: a polling snapshot and diff over `walk`; a truncated scan claims no removals | `vn-platform` |
| Git | vn-personal shells out to `git` | `git`: `status`/`pull`/`clone` as argv, `.git` required, credentials in a URL refused, deadline and cap | `vn-platform` |
| Elevation / battery | vn-ranger's OS probes | `elevation`: is-elevated with no `unsafe` (procfs, `id -u`, `whoami` SIDs); `power`: one battery reading (sysfs, `pmset`, CIM) behind a short cache | `vn-platform` |
| Logging | ad hoc in four applications | `log`: per-module directives, a writer thread behind a bounded queue, millisecond timestamps, rotation with retention, JSONL, a panic hook and `tail(path, offset)`; `vn_core::log` is the pure line, level and filter; `vn_shell::logs` is the live, filtered view | `vn-core`, `vn-platform`, `vn-shell` |
| HTTP with the OS trust store | `vnl-native/http.rs`, `vnp-host/ollama.rs` | `http`: bounded `GET`/`POST`, platform verifier | `vn-net` |
| API response cache | `vnl-native/cache.rs` | `cache`: TTL JSON cache | `vn-net` |
| GitHub releases | `vnl-native/feed.rs`, `vnp-host/github.rs` | `github`: releases, assets, the one asset for a target | `vn-net` |
| Local model server | `vnp-host/ollama.rs` | `ollama`: tags, version, chat, generate, the `tools` a chat offers with each proposed call reported as it arrives, and the token counts with their generation time | `vn-net` |
| Is it reachable? | `vnp-host/connectivity.rs` | `connectivity`: DNS and TCP reported separately | `vn-net` |
| Machine facts | `vnp-host/sys.rs`, `vnr-native/collect/host.rs` | `sys`: one snapshot, formatted | `vn-sys` |
| Theme and widgets | four copies of `theme.rs` / `widgets.rs` | `theme`, `widgets` | `vn-ui` |
| Icons, fonts, modal, mark | four copies | `icons`, `fonts`, `modal`, `brand` | `vn-ui` |
| App chrome | four copies of `app.rs` | `Chrome`, `Screen`, `View`, `launch`, `Prefs` | `vn-shell` |
| Background jobs UI | `vnp` worker/job board, `vnr` scan channels | `jobs::Jobs` | `vn-shell` |
| Headless UI tests | four hand-rolled harnesses | `draw`, `step`, `Drawn` | `vn-ui-test` |
| Charts | finance, ranger and personal draw by hand | `chart`: `LineChart`, `BarChart`, `Sparkline`, `ChartStyle`; borrowed data, bounded, theme colours | `vn-ui` |
| Window geometry | the four applications remembered the screen but not the window | `geometry`: `WindowGeometry`, `GeometryLimits`, `resolved`, `WindowState`, `GeometryPrefs`, `native_options_with_geometry` | `vn-shell` |
| Dataflow graph model and engine | the editor needs a headless graph; no downstream consumer yet | `vn-graph`: `NodeId`/`PinId`/`LinkId`, typed pins, one wire per input, fan-out, cycles refused with their path, `Limits`, deterministic `BTreeMap` indexes; `Value`, `Params`, `NodeSpec`/`NodeRegistry`, `Plan`, `Evaluator`, `Report`, `Budget` | `vn-graph` |
| Real-time audio engine | no downstream audio application exists yet; the reference application is the first consumer and the audio crates are the recorded platform exception | `vn-audio`: planar blocks, `Processor`, a compiled DAG, an absolute scheduled-event timeline, a lossless target rail, a public offline driver, compiled parameter metadata and readback, the reference nodes including `Signal`, `Envelope` (with audio-rate time inputs), `ChannelStrip`, `Mixer`, `DcBlocker` and `Filter` (12/24 dB low/high/band, blended pass and shelf responses), and the A7 `Lfo` (thirteen waveform codes, phase, reset), `OscStack`, `ModulationMatrix`/`VoiceSignal`, voice allocator and `VoiceBuilder`/`VoiceAtlas` (shared and per-voice LFOs, three envelopes, envelope-time targets) plus pure preview helpers; `vn-audio-io`: cpal output, lock-free scheduled events, target table, format conversion and status counters; `vn-audio-analysis`: control-side spectrum; `vn-audio-file`, `vn-audio-rate` and `vn-audio-session`: codecs, rate adapter and composition | `vn-audio`, `vn-audio-io`, `vn-audio-file`, `vn-audio-rate`, `vn-audio-session`, `vn-audio-analysis` |

## Admitted by a recorded exception

The full design, the real-time-safety classes and the priority order for the earlier waves is
in [`UPSTREAM-CANDIDATES.md`](UPSTREAM-CANDIDATES.md). Wave one and wave two are closed, and
the 0.3.x line closed the seams the four ports exposed and added the chart, the window
geometry, the graph model and its engine.

The node graph is the current wave and has its own plan in [`PLAN-NODES.md`](PLAN-NODES.md).
The model and the engine have landed; the canvas and the file format have not. It is admitted
by a deliberate exception to the two-consumer rule — the reference application is not a
downstream application — because the model is generic, the demo is a real consumer, and the
next port is the API review.
[`PLAN-NODES.md`](PLAN-NODES.md) §4 records the cost.

| Area | Why it is admitted now | Shape it should take |
| --- | --- | --- |
| **Node editor** | The kit has no canvas. The demo is the first surface, and a canvas is where a paint regression hides. | `vn-ui::nodes`: pan/zoom, culling, hit testing, selection, wire dragging, a palette, an inspector and an accessible outline; theme tokens only, no I/O. |
| **Audio foundation** | The engine is generic so audio applications can reuse it; the reference application's Audio screen is the first consumer. The two-consumer exception is recorded, and the risks/non-goals are in [`AUDIO.md`](AUDIO.md). | `vn-audio` (pure, allocation-free render) and `vn-audio-io` (the only crate that opens a device); a real second audio application is the API review. |
| **VST Craft installer interface** | Approved by the maintainer on 2026-12-25 as a product-specific exception to the two-consumer rule. `VST_Craft_Installer` is the first consumer. The aim is to shrink installer-owned UI code without putting DAW or plug-in-suite concepts into `vn-ui`. | `vn-installer-ui`: the rack layout, product theme and dialogs; a resolved display snapshot in, owned installer intents out. Depends on `egui` only; no filesystem, network or installer dependency. The boundary is in [`INSTALLER-UI.md`](INSTALLER-UI.md); 0.7.0 added the scaffold and 0.8.0 the renderer. |

## Next (interface clear, two consumers)

The candidates below have their consumers today; none is committed until a phase owns it.

| Area | Why it is not here yet | Shape it should take |
| --- | --- | --- |
| **Tray** | `tray-icon` + `ksni` is a platform matrix, and vn-ranger is the only application with a working one today. It needs a real desktop session to verify. | `vn-platform::tray` behind a `tray` feature: one menu model, one event queue, `poll()`; vn-personal's stub becomes the second consumer. |

## Downstream, and staying there

| Area | Repository | Why it stays |
| --- | --- | --- |
| Tax calendar, rule packs, estimates, NIF, receipt parsing | vn-finance | Portuguese tax law, not a primitive. |
| Vault, ledgers, document corpus, pack search | vn-finance | The product's data model. |
| Collectors: processes, autoruns, listeners, packages, tasks, flows | vn-ranger | Security domain; `vn-platform` gives it a runner and a snapshot. |
| Rules, findings, quarantine, clean, sigma, packs | vn-ranger | The product's decisions and its safety vocabulary. |
| Docker app plans, script allow-list, MCP table, Zotero, downloads catalog | vn-personal | Product policy. |
| Launcher catalogue, manifest, feed semantics, uninstall policy | vn-launcher | Product catalogue and policy. |
| Every page, every screen, every string | all four | The product. |

## What "better in vn-core" means concretely

These are the defects the survey found repeated, and what the shared version fixes:

1. **A file lock refused by another process was treated as acquired.** `try_lock_exclusive`
   returns `Ok(false)`, and four applications checked only the error. `InstanceGuard` now
   matches on the boolean.
2. **A job board drew every job twice** because the row was pushed in `spawn` and again on
   the `Started` event. The board owns the row and the event is notification only.
3. **A cancelled job was reported as a failure** where the cancel was inferred from a
   closed channel. The flag is now read, and `Cancelled` is its own outcome.
4. **A corrupt settings file could stop a window from opening.** `Load` makes corruption a
   sentence and the defaults.
5. **A URL opener that would have passed a query string was refused** because `&` was on a
   shell-metacharacter list while the opener uses an argument vector. The list now matches
   the real threat (operators, quotes, control characters), not a copy of one.
6. **Two pages of one window could disagree about the machine** because each called
   `sysinfo` at its own moment. `vn-sys::cached()` is one reading; a fresh one is a
   deliberate call.
7. **Each application had its own HTTP stack**, with different timeouts, different
   certificate handling and no byte cap. `vn-net::http` is one stack with one policy.
8. **Each application had its own palette** and its own contrast tests — or none. The
   palette is now tested for every accent in both modes.
