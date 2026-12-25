# Architecture

This document states the rules the code is held to. The reasoning behind the repository
is in [`PLAN.md`](PLAN.md); the next wave is in [`PLAN-NODES.md`](PLAN-NODES.md).

## 1. The dependency law

```
vn-core  ←  vn-platform  ←  vn-shell  ←  application
   ↑             ↑             ↑
   ├── vn-net    └── vn-ui ────┘
   └── vn-sys

vn-pdf  (bytes → pages; miniz_oxide is its only dependency — no vn-* crate)
vn-docker  (strings → an argv; serde_json is its only dependency — no vn-* crate)
vn-graph  (a graph → values; vn-core is its only dependency — no egui)
vn-ui::nodes  (the canvas; vn-graph and egui, and nothing else)
vn-audio  (blocks → a prepared render plan; no dependency, no I/O)
vn-audio-file  (a bounded WAV/FLAC stream/an engine → blocks and rings; vn-audio, rtrb, optional flac-codec)
vn-audio-rate  (blocks at one rate → blocks at another; rubato)
vn-audio-session  (file + rate + engine + device composition; the three audio adapters)
vn-audio-analysis  (dBFS bins → a bounded spectrum; rustfft, no I/O, no engine dependency)
vn-audio-io  (a prepared engine → a cpal stream; vn-audio, cpal, rtrb, optional output tap)
vn-installer-ui  (VST Craft Installer's product surface; egui only, no I/O or eframe)
```

| Rule | Why it exists | How it is enforced |
| --- | --- | --- |
| `vn-core` has **no dependencies at all** | A pure crate can be tested with no machine, no clock and no filesystem, and an application that uses it inherits nothing | `Cargo.toml` plus `xtask audit`: `std::fs`, `std::process`, `std::net` and `thread::sleep` are refused |
| `vn-platform` is the only crate that touches the machine | One place to review for a path escape, a partial write or an orphan process | Code review plus the dependency graph; `vn-net` is the one exception, and only for the bytes it downloads and caches |
| `vn-net` is the only crate that opens a socket | Two applications promise in print that they have no socket, and prove it from their lockfile | It is a separate crate, never a feature; `xtask audit` walks the application graph with `cargo tree` |
| `vn-sys` is separate from `vn-platform` | `sysinfo` is not small, and an application that needs a folder and a lock should not compile it | Manifest |
| The application is never a dependency | The core is independent; the example implements it | `xtask audit`: every core crate's `cargo tree` must be free of `vn-core-demo` |
| `vn-ui` depends on `egui` but not `eframe` | A drawing crate can be exercised headlessly; a window cannot | Manifest |
| `vn-installer-ui` is product-specific, not part of the generic kit | Its rack layout may name installer concepts; `vn-ui` and the shell must stay usable by every suite application | Manifest and code review; [`INSTALLER-UI.md`](INSTALLER-UI.md) records the boundary |
| `vn-installer-ui` draws only | It receives a display snapshot and returns intents; installation policy and I/O stay in the installer | `xtask audit` (`PURE_CRATES`), manifest and code review |
| `vn-graph` is pure and headless | The dataflow model must be testable without a window, a file or a clock, and the canvas may depend on it | `xtask audit` (`PURE_CRATES`) and the manifest |
| `vn-audio` is pure and allocation-free on the render path | A device callback cannot allocate, lock or wait, and the graph must be testable without a device | `xtask audit` (`PURE_CRATES`), `unsafe_code = "forbid"`, and the `assert_no_alloc` render test |
| `vn-audio-io` is the only crate that opens audio devices | The engine must not know cpal, and an application without the audio feature must not link it | Manifest; the reference application's `audio` feature owns the optional dependency |
| `vn-ui::nodes` depends on `vn-graph` | The canvas edits the model; it must not own a second copy that can disagree | Manifest and code review |
| `vn-shell` is the only crate that depends on `eframe` | One window, one event loop, one place where the frame is owned | Manifest |
| A module that carries a dependency is a **feature** | An application that paints cards should not compile a PDF layout engine, a Markdown parser or a dataflow model it never calls. Off by default, so the cost is named at the call site | `xtask` builds `vn-ui` with no features and the reference application with no capability |
| A capability that opens a socket stays a **crate** | A disabled optional dependency still appears in `Cargo.lock`, and the no-network audit reads the graph | `vn-net` is never a feature of a crate a no-network application depends on |
| No crate ships `unsafe` | The suite's safety claim | `unsafe_code = "forbid"` in every crate plus a textual audit |

`vn-ui-test` depends only on `egui`, so `vn-ui` (or an application) can use it as a
dev-dependency without a cycle.

**The module contract.** Three shapes, one rule each:

- a pure module with no dependency lives in `vn-core` and costs a second to compile;
- a module that needs a dependency is a module plus an optional dependency plus a feature,
  off by default (`vn_ui::markdown`, `vn_ui::document`, `vn_ui::nodes`, `vn_pdf`'s `render`,
  `vn_platform`'s `archive`, `vn_graph`'s `file`);
- anything that opens a socket is its own crate, never a feature.

The reference application is the same rule at the product level: `net`, `pdf`, `doc`, `sys`
and `audio` are features, `full` is all five, and `--no-default-features` is a window with
the suite's own screens and no product capability. `xtask` compiles both, so a capability
that quietly becomes mandatory fails the gate rather than a downstream build. The audio
feature is what brings `cpal` and the device layer into the application; it is not a feature
of a crate that promises to be pure.

## 2. The crates

### 2.1 `vn-core` — the vocabulary

Pure functions and small types, no I/O, no clock. Every value a program would otherwise
fetch from the machine is *passed in*.

| Module | Contract |
| --- | --- |
| `time` | Civil date ↔ days arithmetic (Hinnant), ISO-8601 formatting **and parsing** into `DateParts` with the offset kept. Never reads a clock. `Age`/`AgeUnit`/`Elapsed` describe a distance for a window to localise or a log to print. |
| `bytes` | `format_bytes` (binary units) and `percent` (bounded, zero-safe). |
| `load` | `Load<T>` and `LoadState`: absent, loaded, or present-and-wrong-with-defaults. |
| `job` | `JobId`, `JobOutcome`, `Progress`, `JobRow`. A cancelled job is not a failure. |
| `notice` | `Notice` and its `Tone`. One sentence, one tone. |
| `output` | Classify a child's line; strip ANSI; split a chunk keeping the tail. |
| `debounce` | A quiet period after a burst, replayed by the caller's timestamps. |
| `schedule` | A seeded, bounded-jitter interval, and "the machine slept" detection. |
| `target` | `Os`, `Arch`, `Target` as data, with asset-name matching. |
| `version` | `Tag::parse` and `is_newer`, total and honest about pre-releases. |
| `text` | `elide`, `elide_middle`, `one_line`, `safe`, `shorten_path`: a cut on a character boundary, and the removal of what deceives a screen. Borrows when it can. |
| `search` | `Query`, `find`, `fold`, `Hit`: case and diacritic folding, a Knuth–Morris–Pratt scan, and the byte range of the match in the original. |
| `color` | `Rgb`: parse, relative luminance, the WCAG contrast ratio, the ink that wins, a mix. `Copy`, and no allocation. |
| `window` | `Window<T>`: a bounded history allocated once, with the mean, max and min over it; `Ema`; `Rate`. The samples a frame draws live here. |
| `diff` | `diff_by`: a merge over two lists sorted by the caller's key, reporting an index into each side, capped. No hash map. |
| `csv` | `write_row` (RFC 4180 quoting plus formula neutralisation) and `parse` (bounded, borrowed cells). |
| `report` | `Problems`: the bounded, deduplicated list of what a parser could not use, with a count of what it dropped. |
| `compare` | `Rule`, `Op`, `Value`, `Kind`: one comparison vocabulary for the rule languages, with `Case` and `Missing` as explicit policies, and `under` for a directory relationship. |
| `lines` | `read`: a record per line, the complete ones kept, a `Problems` report with line numbers, and a torn tail named as a crash rather than corruption. |
| `hex` | `encode`, `decode`, `is_hex`, `short(digest, n)`: lowercase hexadecimal, and the name a digest makes. |
| `log` | `Level`, `Record`, `Line`, `Filter` and `Directive`: a log line as data, a borrowed parse of the text format, and per-module filtering with the longest target winning at a `::` boundary. No clock, no file, no thread; the timestamp is a field and the sink is the caller's. |

**Non-goals:** configuration schemas, domain types, anything that needs a `Path`.

### 2.2 `vn-platform` — the machine

The only crate that reads a file, takes a lock, starts a process, opens a URL or installs
a logger. It never depends on egui.

| Module | Contract |
| --- | --- |
| `paths` | One folder policy: absolute environment override → per-user directories resolved from the standard library (`APPDATA`/`LOCALAPPDATA`, `~/Library`, `XDG_*`) → writability probe → local/temp fallback, with a note explaining any move. `Paths::read_only` is the probe's answer kept: a folder can exist and refuse every write, and the application needs to know that before it builds a save button. |
| `store` | `JsonFile<T>` and `write_atomic`: unique temp, `sync_all`, rename (retried on Windows sharing violations), directory sync. A corrupt file is `Load::invalid`, not an error. `StoreError::is_read_only` separates a folder that refuses writes from one bad file, so a caller can keep its settings in memory for the session instead of retrying the same failure. |
| `instance` | `InstanceGuard`: advisory exclusive lock released by the OS; `request_wake`/`take_wake`; `request_stop`/`take_stop`. `try_lock_exclusive` returning `Ok(false)` is *held*, not success — and a caller must tell `LockError::Held` from `LockError::Io`: a lock that cannot be taken is not a second window, and treating it as one is an application that exits without opening. |
| `runner` | Process groups (a job object on Windows), streamed lines, cooperative cancel via `AtomicBool`, `CREATE_NO_WINDOW`, `capture`, `available`. |
| `open` | URL scheme allow-list and shell-metacharacter refusal; open a path; reveal it. |
| `hash` | Streaming SHA-256 with a size cap, plus a size+mtime cache that cannot report a stale digest as current, and a `Hasher` for bytes a caller produces. |
| `walk` | `WalkOptions`, `Entry`, `WalkReport`: depth and entry caps, deterministic name order, symlinks recorded and not followed, devices never yielded, every problem a recorded skip. |
| `archive` | `unpack_zip` with `ArchiveLimits`: names validated component by component, entry/total/ratio budgets enforced while reading, extraction staged beside the destination and renamed into place. |
| `autostart` | `entry`, `install`, `remove`, `installed`: a LaunchAgent plist, a Linux `.desktop` entry and a Windows Startup `.cmd`, built without I/O; the folder is the caller's. |
| `detect` | `search`/`find`: absolute `PATH` entries only, `PATHEXT` on Windows, a name with a separator refused. |
| `watch` | `Watcher`: a snapshot and diff over `walk`; a truncated or cancelled scan never claims a removal. |
| `git` | `status`, `pull`, `clone` as argv; `.git` required; credentials in a URL refused; a deadline and cap per call. |
| `elevation` | `is_elevated` (cached) and `probe`: `/proc/self/status`, `id -u`, or `whoami`'s integrity SID. It reports the fact; it never raises a prompt or elevates. |
| `power` | `battery`/`refresh`: sysfs, `pmset`, or a literal CIM query, behind a 30 s cache; `None` on a machine without a battery. |
| `log` | One logger: per-module `RUST_LOG`-shaped directives, a writer thread behind a bounded `try_send` queue (a dropped record is counted, never waited for), timestamps to the millisecond, `<data>/logs/<app>.log` rotated at 8 MiB with `keep` copies, optional JSONL, a panic hook, and `tail(path, offset)` for a caller following the file. |

**Non-goals:** networking (that is `vn-net`), any UI, any domain decision.

### 2.3 `vn-net` — the opt-in network half

`http::Client` is a bounded `GET`/`POST` with a 10 s connect and 25 s global timeout, the
**platform** certificate verifier (not a bundled root store), a status returned as data, a
byte cap enforced while reading, and `get_to_writer` for a streamed body with progress and
cancellation.

Above it, the modules the applications already needed:

- `download` — a part file, a streamed SHA-256, a digest check and the rename that makes the
  file appear; `install` is the same pipeline ending in `vn_platform::archive::unpack_zip`;
- `stream` — one `POST` whose answer is handed over a line at a time, with an `Abort` that
  shuts the socket so a read blocked on it returns instead of waiting for the next token.
  Chunked and close-delimited answers are both read and both capped while reading, and
  `https` is refused rather than upgraded silently, because a TLS connection here has no
  exterior handle and Stop would stop the drawing without stopping the server;
- `github` — releases as data, with `asset_for(target)` returning the one asset that names
  the target (and `None` when two do, because a guess installs the wrong program), and an
  account's public repositories listed from the endpoint its kind of owner answers on;
- `fetch` — the `vn_media::Fetch` seam: a `GET` that refuses every address this machine owns
  (loopback, private, link-local, carrier-grade NAT, benchmarking, reserved), with the policy
  pinned inside ureq's resolver so the address connected to is the address that was checked.
  Redirects are followed here, five at most, each one re-checked;
- `ollama` — a typed client for the local model server: tags, version, chat, generate, and
  `chat_stream`, which hands over the answer as it is written and returns the counts the
  last line carries;
- `connectivity` — DNS and TCP reported separately, because they fail separately and "no
  internet" hides which one it is; `survey` is the whole report a Network page draws, with the
  interfaces pushed in by the caller so this crate carries no system-information dependency;
- `cache::ResponseCache` — a TTL cache written through `JsonFile`.

It writes exactly three kinds of file, all its own: the part file of a download, the archive
an install downloads and removes again, and the response cache — and it reads a local file
only while unpacking that archive through `vn-platform`. It starts no process and reads no
environment.

An application that must not open a socket does not depend on this crate. That is the
whole design: a disabled optional dependency still appears in `Cargo.lock`, and the
no-network audit reads the graph, so a feature flag would not survive it.

### 2.3a `vn-sys` — the machine, read once

`Facts` is one reading of the OS, architecture, hostname, cores, memory and uptime, plus
the formatting a status line needs. `snapshot()` is the call that costs; `cached()` is the
value for the places that only need "which machine is this". Kept out of `vn-platform` so
that `sysinfo` is compiled only by an application that asks for it.

### 2.3b `vn-pdf` — the document

`load(bytes, &Limits)` returns a `Document` of pages: positioned `TextItem`s, rows, and a
`problems` list naming what could not be read. It does no I/O and holds no state, so a
caller reads the file under its own path policy and the crate is tested with bytes.

| Module | Contract |
| --- | --- |
| `object` | The PDF object grammar over bytes: names, numbers, strings, arrays, dictionaries, references. Nesting is capped and every value is charged to a budget. |
| `filter` | `FlateDecode` through `miniz_oxide`'s **bounded** inflate; `HasMoreOutput` is a limit, not corruption. |
| `cmap` | `/ToUnicode` `bfchar`/`bfrange` into `code → text`, capped at one BMP. |
| `encoding` | The one-byte base encodings (WinAnsi, MacRoman, Standard) and `/Differences` glyph names, including `uniXXXX`/`uXXXX` escapes. |
| `content` | The text operators (`Tf`, `TL`, `Td`, `TD`, `Tm`, `T*`, `Tj`, `TJ`, `'`, `"`, `q`/`Q`/`cm`) into positioned runs. |
| `layout` | Runs sharing a baseline into rows. |
| `document` | The object scan, the page tree with inherited resources and media boxes, fonts, metadata, and the one `Limits` every step spends. |

The limits are the contract: file, objects, values, page depth, pages, inflated bytes and
text. A budget that protects the process is a hard `PdfError::LimitExceeded`; a budget about
the result truncates and says so in `Document::problems`, because half a document is still
a document.

Object streams, cross-reference streams and `/Prev` chains are read: the xref is followed
for `/Root`, `/Info` and `/Encrypt`, every `/ObjStm` is expanded, and a number defined twice
is decided by the file position of the definition, so an incremental update wins.

The `render` feature draws a page instead of describing it: `render(bytes, page, width)`
returns a `Raster` of premultiplied RGBA8 on white, through `hayro`. It is off by default,
because a consumer that reads text should not link a rasteriser, and it keeps the same
discipline as `load`: the width is raised to a readable minimum and the scale is clamped to
`MAX_SCALE` and the `MAX_WIDTH`/`MAX_HEIGHT` budget *before* the allocation. `Raster::has_ink`
is there because a page that was asked for and came back blank is the shape a broken
renderer has, and a caller should be able to tell that from a blank page.

**Non-goals:** forms, annotations, JavaScript and encryption. Character widths
are not read either: the reader keeps the **start** of each run, which is what rows need,
and an approximated advance would add error to the one coordinate that matters.

### 2.3c `vn-docker` — commands as data

`vn-docker` is the safe vocabulary, and `vn-platform::docker` is the executor: the split
that keeps the argv and the parsers testable with strings while the machine stays in one
place.

| Module | Contract |
| --- | --- |
| `ContainerId`, `ImageId` | Validated on construction: 12–64 hex or a name for a container; a reference that cannot begin with `-` for an image. |
| `Command` | `Ps`, `Inspect`, `Logs`, `Stats`, `Version`, `Info`, `Start`, `Stop`, `Restart`, `RemoveContainer`, `RemoveImage`; `argv()` is the whole call, `changes()` says whether it mutates. |
| `parse_ps`, `parse_inspect` | The CLI's JSON into `Container { id, name, image, state, status, ports }`; a missing field is a default or a typed error, never a panic. |

`vn-platform::docker::run` runs the argv through `runner::capture_with` with a deadline and
a per-stream cap, and turns a permission error into a sentence rather than an elevation.

### 2.3d `vn-signature` — body signatures as data

A signature database is a file somebody else wrote, so the crate that reads one is a parser of
hostile input: it is bounded by a `Limits`, it refuses with the byte offset that caused the
refusal, and a match spends from a `Budget` so a pattern cannot cost more than the file is long.

| Module | Contract |
| --- | --- |
| `Pattern` | The hex vocabulary — bytes, `??`, `{n}`, `{n-m}`, `{n-}`, `*`, `(aa\|bb)` — compiled under `Limits`; `find` matches under a `Budget`, anchored on the leading literal run. |
| `Signature`, `parse_line` | One `.ndb` line: name, target, offset, pattern, optional size range. A name with a colon, an unknown target and a bad pattern are each a typed refusal. |
| `parse_library` | Reads a whole database, keeping the good lines and reporting every bad one through `vn_core::Problems` — a typo in one line does not disable nine hundred signatures. |

Its only dependency is `vn-core`, for `Problems`. There is no I/O and no `unsafe`: the caller
reads the bytes.

### 2.3e `vn-binary` — the shape of an executable

The header of an executable is a set of facts a person can check with a hex editor: how many
sections are declared, whether any is both writable and executable, what it imports, how much of
it is high-entropy data, and whether something was appended after the last section.

| Module | Contract |
| --- | --- |
| `read` | `Structure { format, machine, bits, entry, sections, writable_executable, imports, import_names, max_entropy_x100, appended_bytes, truncated }`, capped by `Limits`. |
| `import_hash` | SHA-256 over each lowercased import name in header order, NUL-separated: two files of one family share it even when their bytes differ. |
| `entropy_x100` | Shannon entropy in hundredths of a bit per byte, from a fixed 256-entry table: 0 for uniform data, 800 when every value appears equally often. |

Parsing is `object` (Apache-2.0 OR MIT), the maintained Rust reader for PE, ELF and Mach-O; the
crate is the bounded summary of what it found. One claim is deliberately narrower than it looks:
a Mach-O section's flags describe its *kind*, not its protection, so a Mach-O section is reported
executable when it holds code and never reported writable.
**Deliberately absent:** `run`, `exec`, `cp`, `system prune`, `volume rm`, `network rm`, and
every bulk operation — those are the application's policy, not a primitive.

### 2.3f `vn-graph` — the dataflow model and engine

A node graph is a program written as a picture: a node is a function, a pin is a typed argument
or result, and a link is a wire from an output to an input. The crate owns the model, the plan
and the executor; an application owns what a node *means*.

| Module | Contract |
| --- | --- |
| `ids` | `NodeId`, `LinkId` (checked `NonZeroU32`) and `PinId { node, kind, port }`. A pin cannot name a different node. |
| `pin` | `PinKind`, `PinType` and `Pin`: the wire rule is exact types, `Any` on either end, and the lossless `Int` → `Float`/`Number` widening. A pin carries an unconnected-input default. |
| `limits` | `Limits`: nodes, links, pins per side, label characters, kind characters and text characters. |
| `model` | `Graph`, `Node`, `Link` and `Layout2d`: add/remove, connect/disconnect, one wire per input, fan-out from an output, cycles refused with their path, deterministic `BTreeMap` indexes, topology and payload revisions, parameters. |
| `error` | `GraphError` and `LimitKind`: every refusal is data, with a sentence a canvas can show. |
| `value` | `Value` (`Bang`, `Bool`, `Int`, `Float`, `Text`, `List`) and `Params`: the data on a wire, its runtime type, checked conversions and a sorted parameter map. |
| `spec` | `NodeSpec`, `PinSpec`, `ParamSpec`, `DefaultValue` and `NodeRegistry`: node kinds as borrowed data, so a palette and a loader share one description. |
| `eval` | `Plan`, `Evaluator`, `Env`, `ValueSink`, `Budget`, `Report` and `evaluate`: a deterministic topological order and a bounded pass that records a failed node and continues the independent branches. |
| `file` | Behind the `file` feature (on by default): `GraphFile`, `NodeFile`, `PinFile`, `ParamFile`, `LinkFile`, `ValueFile`, `FloatFile` and `FileError`; `Graph::to_file` writes a document and `GraphFile::into_graph` checks every id, link, type, length and limit before it builds a graph. Schema 1; an unknown version is a typed refusal. |

The crate is pure: no egui, no file, no clock and no thread. It is in the purity audit beside
`vn-pdf` and `vn-docker`, and `xtask` also builds it with `--no-default-features` so the claim
that `serde` is optional is compiled rather than asserted. The application owns the evaluator
that gives its kinds meaning, and the canvas draws what the model holds.

`memo` is the second executor: `Memo` keeps each node's last key and outputs, and
`evaluate_memo` reuses a node when its kind, label, parameters and input values are unchanged.
The key is compared by equality, not by a hash, because a collision would reuse a value the
node never produced. Caching is opt-in per node through `Evaluator::cacheable`, whose default
is `false`: the key cannot see `Env`, so a node that reads the clock must be able to refuse.
A canvas that used to re-run every node on every edit now re-runs the dirty branch.

### 2.3g `vn-audio` and `vn-audio-io` — sound as blocks and a device

`vn-audio` is the pure engine. `InputBlock` and `OutputBlock` are planar views over caller-owned
buffers. `Processor` is one stateful unit; its channel counts are fixed at construction, and
`prepare` is the one method that may allocate. `EngineBuilder` takes nodes under unique stable
`NodeKey`s, inputs and outputs in insertion order, refuses a source that is not earlier than
its target, collects each node's descriptors into the sorted key-addressed parameter map, sizes
the pending schedule, fills every scratch buffer and calls `prepare`; `Engine::process` then
renders a block with no allocator, lock, file or clock. `ScheduledEvent` is the public timeline
input: it names a stable node key, the engine retains future events in a schedule ordered by
frame and arrival, and it converts due events to the block-local `Event`s a `Processor`
receives. `ParameterTarget` is the immediate control input, addressed by `(NodeKey,
ParameterId)`: `Engine::process_with_targets` applies accepted targets at the block's first
frame, before scheduled events, and reserves event slots so a full schedule or target cannot
displace the other. A processor may also generate parameter events for later nodes in the same
block through `Processor::drain_generated_events`; the engine validates and delivers them at
their block-local frame and counts a target that already ran or an unknown parameter as a
dropped event. `NodeId` is the compiled slot used for wiring and the processor-facing
`Event`. `GraphPlan` owns the compiled nodes, scratch, key map, parameter map and output buffer.
`Engine` owns the plan plus the timeline, transition state and counters; `Engine::install_plan`
replaces the plan at a block boundary with a cut or an equal-gain fade, and keeps the old plan
until `take_retired_plan` returns it. A cut can retain unchanged processors; a fade starts fresh
processors.
`Engine::render_offline` is the public deterministic planar-buffer driver over the same block
path; it starts at the current frame, validates the channel shape, allocates its block scratch
once, submits the first targets and schedule once, and returns `OfflineError` for a bad buffer.
`Processor::parameter_value` and `Engine::parameter_value` read the target value, and
`Engine::parameters` exposes the sorted address and descriptor list.
`Gain`, `Sine` and `Signal` are the reference smooth nodes; `Signal` covers ten source shapes,
including three noise colors, DC, impulse and a logarithmic sweep, and crossfades between
shapes. `Envelope`, `ChannelStrip`, `Mixer`, `DcBlocker` and `Filter` form the reference voice
and signal chain; each node declares its controls through `Processor::parameters()`. The
synth-core primitives are `poly::VoiceAllocator` (fixed-capacity note policy with sustain,
mono/legato and `Portamento`), the `Lfo` generator (thirteen waveform codes, rate, depth,
phase, reset and deterministic random state), `OscStack` (primary and second unison banks with
detune/spread, harmonize and transpose/tune controls, bidirectional cross modulation, hard
sync, a seeded noise source and feedback with transpose/tune, plus a sub oscillator with a
one/two-octave switch and phase-shuffle, saturation, pulse width and twelve band-limited
periodic waveforms), `ModulationMatrix`/`VoiceSignal` (bounded audio-rate routing with 32 live
signed row depths and per-voice velocity/key/aftertouch/gate/pitch-bend/mod-wheel/raw-pitch-wheel/
random), `ModulationReadback`
(fixed atomic slots that publish the latest source value per voice, including the amplitude
envelope's control level), `Envelope` (delay, hold,
ADSR, curve and seven audio-rate time inputs), `Filter` (one-pole/biquad, 12/24 dB
low/high/band, blended pass and low/band/high shelf answers, drive, invertible keytrack,
envelope depth and optional modulation inputs), the master-tail `Distortion`, `Delay`,
`Reverb`, `Formant` and `Stutter` processors, `StepSequencer` (tempo-synced signed steps with
value, reset and position readback), `Arpeggiator` (held-note order and octave policy), a pure
`tempo` helper (twelve synced divisions and Seconds/Tempo/Dotted/Triplets mapping), `MidiParser`/
`MidiMessage` (pure MIDI 1.0 byte parsing with channel preservation), and
`VoiceBuilder`/`VoiceAtlas` (templated voice chains with stable keys, up to three shared LFOs,
an optional per-voice LFO, optional filter and modulation envelopes, an optional master filter,
an optional effects chain, optional step sequencer, optional modulation-source readback,
amplitude envelope-time targets, R2 oscillator/filter/per-voice-LFO modulation targets, R3
shared targets and the R4a amplitude-envelope source, route catalogues and validation, a
route-aware voice matrix (up to 32 routes) and the legacy fixed template plus allocation-free
note-event mapping). The
allocation test also
runs a complete modulated voice graph. The ABI-shaped guarantees are checked by
the `assert_no_alloc` test binary, including the full two-voice chain, the target path and the
scheduled event path, not only by review. `vn-audio`
deliberately does not depend on `vn-graph`: the value graph is an authoring model, not a block
scheduler. The reference application exposes the Synth surface over its own 32-voice prepared
graph with a live 1–32 allocation limit: a playable `KeyboardView` feeds the allocator, two
shared LFOs and one per-voice LFO, three envelopes, the route-based matrix with a route
editor and the R1/R2 target catalogue, aftertouch, pitch bend, the five-node effects chain,
the tempo-synced step sequencer and live modulation-source meters are wired, the arpeggiator
schedules held notes, a Voice ·
Analysis card traces the selected voice's envelope, poly-LFO and bounded waveform readback, and
a version-3 `SynthPatch` document saves and loads the Synth controls (including the formant
per-band tuner) and route list through the application's data folder while an embedded bank of
original factory patches sits beside it. Its MIDI/MPE byte parser decodes RPN data entry and
the channel router applies the MPE zones and timbre; it is in-process; the app lists MIDI inputs and opens the selected port through `midir` on its worker,
forwarding raw bytes to that parser rather than into the audio callback. Plugin hosting is
deferred. The Audio page opens on Synth; installing its prepared plan happens at a block
boundary, and the Info panel reaches the Signal & mixer test bench and Analysis view.

`vn-audio-io` is the only crate that opens an audio device. `output_devices` lists cpal outputs.
`Output::start(request, engine)` checks the engine's shape, builds one target slot per declared
parameter, selects a cpal config for the exact rate and channel count, builds the typed stream
for every sample format it handles, moves the engine into the callback and starts the stream.
The callback drains a bounded `rtrb` queue of scheduled events, reads changed target slots from
the separate target table, submits each drained event once, splits callbacks longer than the
prepared block, converts planar `f64` to the device's interleaved format, and updates the
left/right/global peak and counter atomics on `OutputStatus`. The engine retains any event due
in a later sub-block or callback. `Duplex::start` adds an input stream on the same device for an
engine with external input channels: the input callback converts into a bounded, preallocated
ring, and the output callback owns the engine timeline and consumes that ring. Overruns and
underruns are counted; each stream records its own callback and capture/playback instants, and
the two stream clocks are not assumed to share an origin. `Capture` is the capture-only path: the
input callback writes interleaved `f64` frames into a bounded recording ring that the control
side drains, which is the surface the loopback measurement reads. `output_devices` and
`input_devices` expose the backend identity where available with structured metadata and a
default flag that prefers identity over display name; `DeviceSelection` is the typed
`Default`/`Name`/`Id` choice.
Stream error callbacks classify cpal `ErrorKind` into `StreamError` and record the last
`StreamFailure`; `OutputStatus` and the handles expose `last_error` and `recovery_needed`, and
`Output::restart`/`Duplex::restart` stop the old stream and open a replacement on the control
side without the callback reopening a device. `measure_round_trip` correlates a known stimulus
with captured loopback and returns a `LatencyReport` that keeps the measured round trip, the
recorded external path, the device path, the spread and the supplied clock relation separate.
The optional `alloc-guard` feature wraps the cpal data and error callbacks in the allocation
guard for an instrumented hardware build; `examples/soak.rs` is the long-run harness and
`examples/loopback.rs` is the measured-loopback tool.
The Audio page draws its stereo meter from those peaks; the peak hold and clip latch stay on
the control side. `OutputHandle` gives the control side the target handle, that queue, those
atomics and a clone of `OutputInfo`; `DuplexHandle` adds the input format and the shared
status. The cpal stream stays on its owner. The layer is exact-rate, baseline-backend and has
no dither, no clock calibration, no hardware loopback row and no completed hardware recovery
row; the full risk and non-goal list is in [`AUDIO.md`](AUDIO.md).

`vn-audio-file` is the bounded content adapter. `WavDecoder`/`WavEncoder` stream caller-owned
planar blocks through an in-crate safe-Rust RIFF/WAVE codec for PCM 8/16/24/32 and IEEE float
32/64, including WAVE_FORMAT_EXTENSIBLE; `FileDecoder`/`FileEncoder` are the explicit `file`
feature, and `render_wav_through_engine`/`record_engine` use the engine's offline path. The
default `live` feature adds `FileSource`/`FileSink` processors over SPSC rings: the control
side pushes/drains whole frames with file I/O off the callback, while the callback counts
underruns or dropped frames. `vn-audio-rate` wraps `rubato` with named `Fast`/`Balanced`/`High` profiles,
caller-owned blocks, a 1:1 bypass and a `RateReport` for latency, tail and flush. The optional
`flac` feature adds `FlacDecoder`/`FlacEncoder` over `flac-codec` for lossless integer PCM
8/16/24/32, sharing the `AudioDecoder`/`AudioEncoder` traits. `vn-audio-session` composes a
bounded decoder → optional rate adapter → `FileSource`/engine → device output, pumps
control-side work, and keeps `SessionLatency`'s declared engine/adapter values separate from a
measured `LatencyReport`. `vn-audio-analysis` is the control-side spectrum adapter: a fixed
Hann window, preallocated FFT plan/scratch and dBFS bins, driven by samples from
`vn-audio-io`'s bounded output tap; it has no I/O and no engine dependency. The UI draws those
bins with `vn-ui::chart::SpectrumChart`. All of these are adapters; only `vn-audio-io` opens
a device, and no codec, file, resampler or FFT dependency enters `vn-audio`. The output tap
adds a bounded callback copy, not an FFT, to the device layer.

The audio contract is described in [`AUDIO.md`](AUDIO.md). A `GraphPlan` is prepared off-thread
and installed at a block boundary by the engine, with the retiring plan returned to the
control side; node latency, tails and compensation are compiled into the plan. The engine has
stable `NodeKey` identity, the `GraphPlan`/`Engine` split, cut/fade install, cut-time processor
retention, the adapter replacement/return queues, stable-key target carry and node latency/tail
metadata. The device layer provides capture, device identity and recovery, classified stream
errors, a measurement core and a capture recording surface; **no hardware row and no 24-hour
soak is claimed yet**. The bounded WAV codec (PCM and float 32/64), file/live
playback/recording adapters, the optional FLAC codec and the explicit resampler are present;
compressed formats beyond FLAC, a sample corpus and a device-level file+rate+device session
remain deferred.

The audio crates use the workspace's **MIT OR Apache-2.0** licence, recorded in
[`AUDIO.md`](AUDIO.md) and the root `NOTICE`. `vn-audio`, `vn-audio-file`, `vn-audio-io`,
`vn-audio-rate`, `vn-audio-session` and `vn-audio-analysis` are admitted as a deliberate
platform exception to the two-consumer rule: the reference application is the first consumer,
the shape is generic, and the first real audio application is the API review.

### 2.4 `vn-ui` — the kit

| Module | Contract |
| --- | --- |
| `theme` | `Brand` (name, tagline, accent, mark, geometry), `Accent` presets, a 30-token `Palette` built from the brand, and `Theme` — palette, `TypeScale` (16 named roles), `Spacing`, `Radii` and `Geometry` in one `Copy` value. `install`/`apply`/`apply_theme` install it; `theme`/`palette`/`is_dark` read it; `refresh_window_theme` tells the native title bar. |
| `widgets` | The vocabulary: cards, sections, KPIs, pills, badges, chips, buttons (four kinds, optional icons, icon buttons and toggles), fields, a search field, separators, empty states, the table and its cells. `Tone` is `vn_core::notice::Tone`. Takes `&str`, never a domain type. |
| `chart` | `LineChart` over borrowed `Series` of `Point`s, `BarChart` with optional labels, and `Sparkline`; `ChartStyle` from the theme. Bounded points/bars, non-finite values skipped, no state and no I/O. |
| `nodes` | The graph canvas: `Transform` (pan/zoom, clamped), `Metrics`/`CanvasStyle` from the theme, `node_rect`/`pin_pos`/`hit_test` as pure geometry, a bounded paint pass with a galley cache, the gestures (`show`), the `Command`/`History` undo log, and the palette, inspector and outline panels. It owns no graph — it borrows one — and does no I/O. |
| `labels` | The chrome's words as a `Copy` value (`Labels::ENGLISH`), so a window in another language supplies its own. |
| `markdown` | An answer or a note as blocks: `parse` reads the Markdown an answer uses into `Block`/`Span`/`Style` without knowing what a font is, and `document` draws each block at the page's measure in the palette in force. An unclosed fence runs to the end of the input, which is what a streaming answer needs. |
| `icons` | 39 painter-drawn line icons on a 16-unit grid. No SVG, no glyph font. |
| `fonts` | Inter (regular and semibold) and JetBrains Mono, embedded; egui's own families remain as fallback. |
| `modal` | One modal surface: dimmed backdrop, title row, draggable title bar, corner resize grip, bounded body with a vertical scroll area, and size limits. `show_with` takes the application's labels; `show` is the deprecated Portuguese default. |
| `brand` | The suite crystal: geometry shared, inlay from the brand's `Mark`; the window icon is rasterised from the same numbers. |

The visual customisation of a whole application is the `Brand` value; the theme it
resolves to is a `Copy` value too, so an application that needs different numbers builds
a `Theme` and installs it with `apply_theme`. The neutral tokens, the spacing, the type
scale and the contrast tests are shared.

Three modules are features and **off by default**: `markdown` (the parser beside the
drawing), `document` (the PDF layout, through `vn-doc`) and `nodes` (the canvas, through
`vn-graph`). `kit` enables all three; an application enables what it paints, and `xtask`
compiles the crate with none of them.

Colour is a contract, not a taste: every text pair clears WCAG AA (4.5:1) in both modes,
and a control boundary and the scroll handle clear 3:1. Four accent families are tested in
both modes, so a new brand cannot silently fail the floor.

### 2.4a `vn-installer-ui` — the product interface

This is the upstream home of VST Craft Installer's interface, admitted by the deliberate
one-consumer exception recorded in [`PLAN-NODES.md`](PLAN-NODES.md) §4. The boundary is
[`INSTALLER-UI.md`](INSTALLER-UI.md): the installer owns the catalogue, files, workers and
policy; this crate owns the rack layout, product theme, controls and dialogs, receives a
resolved display snapshot and returns owned intents. It may name the installer's concepts;
it must not depend on the installer or move `vn-ui`'s generic kit toward one product.

Version 0.7.0 added the scaffold. Version 0.8.0 contains the renderer after the installer
cutover. The crate depends on `egui` only, never `eframe`; the installer keeps the window and
event loop. It is in the purity audit and must not open a file, spawn a process, use a socket
or sleep. Palette and layout-helper tests live here; the installer keeps the end-to-end
headless interaction coverage that drives the full application through its view/intent
adapter.

### 2.5 `vn-shell` — the window

The only `eframe` dependency. Generic over an application's `Screen` enum and its action
type; it never matches on either.

```rust
let output = chrome.show(ui, &view, &mut |ui, screen| {
    pages::show(ui, screen, &mut state)   // returns Vec<Action>
});
for event in output.events { /* SetScreen, SetDark, DismissNotice */ }
for action in output.actions { /* the application's own enum */ }
```

`Chrome` owns: the top bar (mark, name, tagline, theme switch, spinner, status slot), the
rail (groups from `Screen::group`, labels, icons, badge counts from a closure, order from
`Screen::ALL`), the page header (label, subtitle, tools slot), the scroll reset on a screen
change, the notice toast, and `Ctrl/Cmd+1..9`. A screen that is its own surface says
`shows_header` false — a conversation, a canvas — and the shell draws no heading and no
outer scroll around it; `fills_width` drops the reading measure and gives the page the whole
content width. Both default to the prose page, so existing screens do not change. Its words
come from `vn_ui::labels::Labels`
(`Chrome::new` is English; `Chrome::with_labels` is any language), and `set_screen` moves
without rebuilding it. `set_focus_mode` leaves out the shell top bar and rail while a page
keeps its own exit control and still receives the whole window. Each rail row is a labelled
button in the accessibility tree, focusable with Tab and activated by Enter or Space — the row
is painted, but it is not a picture. It persists a screen slug and the palette.

The rail scrolls and its foot does not: a product's page list grows, a window keeps its
minimum height, and the two meet in a `ScrollArea` around the rows, so a screen beyond the
fold is reachable rather than painted past the bottom of the window.

`jobs::Jobs` is the background-work board: `spawn` returns a `JobId` before the thread
starts, progress and outcome arrive as events, the worker calls `request_repaint`, a panic
becomes `Failed`, a cancelled flag becomes `Cancelled`, and a finished job leaves the
cancel registry.

`logs::Logs` is the live view over `vn_platform::log`: a bounded `Window` of 5 000
records, drained with `try_recv` (512 a frame), filtered by a level floor, a target prefix
and a folded search, and drawn as at most 400 monospace rows. Follow, pause, newest-first,
clear and reveal are here; the view never opens a file on a paint pass.

`prefs::Prefs` is a `JsonFile<WindowPrefs>` holding the screen slug and the palette. A
missing file is the suite's default — **dark** — so the first frame of a new profile is the
one the four applications show; light is a choice and is persisted.

`launch` assembles the viewport (title, app id, start/min size, icon) and installs the
fonts, the brand and the palette before the first frame.

`geometry` is the window as a value: `WindowGeometry` (position, size, maximised, fullscreen),
`GeometryLimits`, the pure `resolved` clamp against a monitor rectangle, and `WindowState` —
the controller that observes `ViewportInfo` and sends `ViewportCommand`s. `GeometryPrefs`
persists it in `window-geometry.json`; `native_options_with_geometry` applies it at launch.
egui reports the current monitor's size, not its origin, so a second monitor is left where
the operating system put it.

**Non-goals:** domain state, a router, a plugin system, a second viewport.

### 2.6 `vn-ui-test` — the headless window

`draw(width, height, |ui| …)` runs `SETTLED` passes in a fresh context and returns the
painted strings with their rectangles; `step` does one pass against a context the caller
owns. Textures are discarded explicitly, because epaint asserts that a delta was handled
and a headless test has no renderer. This is how a page can be tested on a CI runner with
no GPU and no display.

## 3. The frame

```
eframe::App::ui(ui)
  └─ DemoApp::frame
       ├─ self.drain()                     consume worker events into the world/log
       ├─ take_wake()                      a second launch asked to come forward
       ├─ Chrome::show
       │    ├─ theme::apply                 only when the palette changed
       │    ├─ theme::refresh_window_theme  one message per window, once focused
       │    ├─ top bar · rail · page header
       │    ├─ page callback → Vec<Action>  the application draws and decides
       │    ├─ notice toast
       │    └─ Ctrl/Cmd+1..9
       ├─ persist the preferences when they changed
       └─ handle each Action                spawn work, store data, notice
```

The page callback is a closure rather than a trait on purpose: the four applications
already have a `show` function returning their own actions, and a closure adapts to it
without a wrapper type, a lifetime parameter on the application struct, or requiring
`World` to implement anything.

## 4. Threads and the real-time promise

The UI thread never blocks: it draws, drains channels and returns. Anything slow goes to
`Jobs::spawn` (or an application's own worker thread) and comes back as an event. The worker
asks the context to repaint because a channel receive cannot wake egui by itself.

The promise is checkable rather than aspirational: `xtask audit` refuses `thread::sleep`,
`std::fs`, `std::process` and `std::net` in `vn-core`, `vn-ui` and `vn-audio`, and the first
three in `vn-shell`. The audio callback is a stricter contract than "does not touch a file":
`vn-audio`'s render path is checked by the `assert_no_alloc` test binary, and the device callback
is written so it has no allocator, lock, log or blocking call of its own. The reference
application's audio work is owned by the worker thread; the UI holds only an `OutputHandle`.

## 5. Files and data

- **Where.** `Paths::for_app(name, prefix)` applies one policy to every application. A
  folder that cannot be written is replaced, and `fallback_note` says so.
- **How.** `write_atomic` is the only writer: temp file, `sync_all`, rename, directory
  sync, retry on a Windows sharing violation.
- **What if it is wrong.** `Load` distinguishes missing from corrupt. Corrupt yields the
  defaults plus a sentence; the window still opens.
- **Preferences.** `window.json` holds the screen slug and the palette. The slug is stable
  and untranslated; it is the one value with a contract outside the process.

## 6. Audits

`cargo xtask audit` runs seven checks, and `cargo xtask ci` runs them after the tests:

1. **unsafe** — no `unsafe ` in any crate or application source;
2. **layers** — `vn-core`, `vn-ui`, `vn-pdf`, `vn-graph`, `vn-audio` and the other
   parser-shaped crates name no filesystem, process, socket or sleeping thread; `vn-shell`
   names no filesystem, process or socket (test modules are excluded);
3. **network** — `cargo tree -p vn-core-demo` contains no HTTP/TLS crate;
4. **independence** — no core crate's `cargo tree` contains the reference application;
5. **text** — no mojibake in a source or document;
6. **dependencies** — every dependency a crate declares is named by that crate's source;
7. **vocabulary** — `vn-core` names no clock, thread, lock or hash map. A timestamp is a
   parameter, nothing in the vocabulary is shared between threads, and output order comes
   from `Ord` rather than from a hash map's iteration.

The workspace also sets `unsafe_code = "forbid"`, `missing_docs = "warn"`, and denies
`unwrap_used`, `expect_used`, `panic`, `todo`, `dbg_macro` and `unimplemented` in library
code. Tests stand the panic lints down at crate level.

## 7. Versioning and release

- One workspace version, one tag per release (`v0.1.4`); every crate moves together.
- Downstream pins an exact tag; `main` is released, `dev` is the next release.
- `0.x` minor bumps may break the API; patch bumps may not. Each release carries an
  `Upgrading` note naming the downstream files a change touches.
- The release workflow packages the tagged tree as one source zip on Ubuntu, after the
  pull-request gate; it builds no platform binaries and no launcher. Only the newest release
  keeps its attached zip.

## 8. What must not enter this repository

Domain logic. A tax rule, a scan collector, a quarantine decision, a document library, a
launcher catalogue, a Portuguese string — none of it belongs here. The rule is: a crate
enters `vn-core` only when at least two downstream applications need it, and a change that
is useful to one application belongs in that application.

## 9. What is guaranteed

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
- **An audio stream that opens silent, and a live synthesized voice chain.** The Audio page
  opens the device with two voice gates closed; `Play signal` opens both and `Stop signal`
  closes them without closing the stream. Each test voice has a source, an ADSR envelope, gain
  and pan; a mixer, master gain, DC blocker and one-pole/biquad filter follow. A source can
  change between ten shapes — including filtered white, pink and brown noise, DC, impulses and a
  logarithmic sweep — while sounding, through a short crossfade. Its stereo meter shows
  per-channel peaks, a decaying peak hold and a latched clip count; the hold and the latch stay
  on the control side. The synthesizer provides a fixed-capacity `VoiceAllocator` (note
  on/off, retrigger, stealing, sustain, mono and polyphonic legato, a live 1–32 polyphony
  limit and `PortamentoType`), an allocation-free `Lfo`, an `OscStack` (two oscillators with
  Helm's unison gain, sub oscillator, noise, FM, sync, feedback, saturation and twelve
  band-limited waves), a bounded audio-rate `ModulationMatrix` with live signed depths and
  `VoiceSignal` sources, three Helm-law envelopes, a filter with 12/24 dB pass and shelf
  responses (the 24 dB law is Helm's square-root two-stage chain), drive, keytrack and
  envelope depth, the `Distortion`, `Delay`, `Reverb`, `Formant` and `Stutter` effects, a
  lock-free `ModulationReadback`, `HardClip` (Helm's ±2.1 master ceiling), the audio-rate
  `ArpeggiatorNode` with engine-generated note events, and `VoiceBuilder`/`VoiceAtlas` for
  stable-key voice chains. The Synth tab runs a 32-voice prepared graph with two shared LFOs,
  one per-voice LFO, three envelopes, the route-based matrix, the five-node effects chain, the
  tempo-synced step sequencer, the audio-rate arpeggiator, MIDI/MPE input with RPN bend-range
  and zone handling, the formant tuner/XY pad, per-voice waveform/LFO traces and an embedded
  factory bank of 24 original presets. The footer splits 2/6 Voice · Dynamics, 3/6 keyboard and
  1/6 Portamento; the keyboard's Hold latch shares the sustain state. The instrument bar keeps
  the patch viewer, output meter/scope, device status popover, Volume/BPM and ARP strip, while
  the modulation matrix and Voice · Analysis are Board/Routes/Voice secondary views. Synth
  focus mode can hide the shell rail and top bar, and the optional neutral Helm skin stays local
  to the Audio page. LFO/step rhythm sync remains control-side; plugin hosting is out of scope.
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
