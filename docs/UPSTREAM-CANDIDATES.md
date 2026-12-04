# Upstream candidates: what else the applications need

Answer to the review request: which downstream functionality is worth moving into the
core as pure, safe Rust, with the two asked-about cases — **Docker** and **PDF** — worked
out in detail. The two **do first** items in §4 are implemented — `vn-platform::walk`,
`vn-platform::archive` and `vn-net::download`/`install_zip` — and §2 is complete: P1–P4 of
`vn-pdf` shipped; the rest is still the design and the argument.

The rule is unchanged: a module moves here when **two applications need it** and its
interface can be stated without a domain type. Where only one application needs it today
(Docker), that is said plainly and the case is made on its own merits.

## 1. The shortlist

| Candidate | Consumers today | Purity | Risk | Effort | Verdict |
| --- | --- | --- | --- | --- | --- |
| **Safe file walk** | finance (corpus), personal (library, downloads), ranger (clean preview) | pure `std` | low | 3 d | **shipped** — `vn-platform::walk` |
| **Download + verify + unpack** | launcher (install), personal (downloads) | `vn-net` + `zip` | medium | 4–5 d | **shipped** — `vn-net::download`, `vn-net::install_zip`, `vn-platform::archive` |
| **PDF text** | finance (receipts), personal (document preview/search) | `miniz_oxide` only | **high** | 10–15 d | **P1–P4 shipped** — `vn-pdf` |
| **Docker client** | personal (today), any suite tool later | runs the CLI | medium | 4–6 d | **shipped** — `vn-docker` + `vn-platform::docker` |
| **Archive unpack** | launcher, personal | `zip`/`tar` | medium | 3 d | **shipped** — `vn-platform::archive` |
| **Git wrapper** | personal | runs `git` | low | 2–3 d | **shipped in 0.1.4** — `vn-platform::git` |
| **Program detection (`PATH`)** | launcher, ranger (dependencies page) | pure `std` | low | 1–2 d | **shipped in 0.1.4** — `vn-platform::detect` |
| **Autostart entries** | ranger, launcher | pure `std` | low | 3 d | **shipped in 0.1.4** — `vn-platform::autostart` |
| **Tray** | ranger (working), personal (stub) | `tray-icon`/`ksni` | medium | 5–8 d | later — needs a desktop session |
| **Watch a folder** | ranger | pure `std` (polling) | low | 2 d | **shipped in 0.1.4** — `vn-platform::watch` |
| **Elevation / battery** | ranger | safe OS wrappers | medium | 2–3 d | **shipped in 0.1.4** — `vn-platform::elevation`, `::power` |
| **SQLite (Zotero)** | personal | large parser or `rusqlite` | high | 15 d+ | **no** for now |
| **MCP server** | personal | domain | medium | — | stays downstream |

`vn-core` is untouched by all of this: every candidate is a new crate or a module in
`vn-platform`/`vn-net`, and none adds a dependency to the vocabulary.

## 2. PDF — a real crate, P1–P4 shipped

### What vn-finance has today

`crates/core/src/pdf.rs` is 1,613 lines and does more than the survey first suggested:

- scans the object graph (`N 0 obj << … >> stream … endstream`) without an xref table;
- inflates `FlateDecode` streams through **`miniz_oxide`** (pure Rust, no C);
- decodes text through `/ToUnicode` CMaps (`bfchar`/`bfrange`) and falls back to cp1252;
- walks the page tree and the content streams (`Tj`, `TJ`, `'`, `"`), producing
  `PdfTextItem`s that `items_to_rows` turns into lines;
- refuses an encrypted file with a sentence, and warns when `/ObjStm` is present;
- returns `PdfText { pages, problems }` — it is allowed to be partial and say so.

It is a good parser. It is **not yet safe to make shared**:

1. **Unbounded inflate.** `miniz_oxide::inflate::decompress_to_vec_zlib` is called with no
   limit. A PDF that expands to gigabytes is a decompression bomb; `miniz_oxide` offers
   `decompress_to_vec_zlib_with_limit`, and the shared module must use it.
2. **No total budget.** Object count, page count, page-tree depth (there is a depth cap of
   64 in `read_value`, but not a global one) and extracted text size are unbounded.
3. **No Object Streams.** Compressed object streams (`/ObjStm`) and cross-reference
   streams are the normal layout of anything produced by a modern office suite; refusing
   them means real invoices are only partially read.
4. **cp1252 only** for fonts without a `ToUnicode` map; no `Differences` array, no
   WinAnsi/MacRoman distinction.
5. **No fuzzing or corpus of hostile files.** The tests cover real documents and a
   truncated file, not an adversarial one.

Those five are exactly the work an upstream crate does once instead of four times.

### What shipped (P1–P4)

`crates/vn-pdf` now holds a bounded reader with no I/O and no `unsafe`: the object graph,
**object streams (`/ObjStm`) and cross-reference streams**, the page tree with inherited
resources and media boxes, `FlateDecode` through `decompress_to_vec_zlib_with_limit`,
`/ToUnicode` and cp1252, content operators into positioned runs, and `layout::rows`. Every
budget is stated in `Limits` and spent while reading; a decompression bomb is
`PdfError::LimitExceeded`, and a partial document carries a `Problem` per thing it could not
use. `items_to_rows` is `vn_pdf::layout::rows`.

P2 added the layout modern producers actually write: the `/ObjStm` table is parsed, the
xref stream (or a classic trailer) is followed for `/Root`, `/Info` and `/Encrypt`, a
`/Prev` chain is followed with a visited set, and an indirect `/Length` is resolved before
the stream is decoded. A number defined twice is decided by the file position of its
definition — an update wins — and the scan skips a stream's bytes so a `12 0 obj` inside
uncompressed content cannot shadow a real object.

P3 added the fonts: a one-byte font is read through its declared `/Encoding` — WinAnsi,
MacRoman or Adobe Standard — and its `/Differences` array, where a glyph name (`eacute`,
`Euro`, `uni20AC`) becomes the character it names. A code the array defines but the reader
does not recognise is dropped rather than decoded as the base encoding's byte. Widths are
not read: the reader keeps the start of each run, and rows do not need an advance.

P4 added the proof: 2,000 PRNG-mutated documents run in the gate from a synthesized corpus,
each refused with a typed error or returned within its `Limits`, and a `cargo-fuzz` target in
`crates/vn-pdf/fuzz` for a deeper run. The corpus is synthesized because a real invoice is
somebody's data, and this repository does not take user data.

### The crate: `vn-pdf` (P1–P4 shipped)

Pure Rust, no I/O, no `unsafe`, one dependency (`miniz_oxide`, MIT / Zlib / Apache-2.0).
Nothing about tax, receipts or Portuguese: it reads a PDF and returns pages of positioned
text; the caller decides what the text means.

```rust
pub struct Limits {
    pub max_file_bytes: usize,      // 64 MiB
    pub max_objects: usize,         // 100_000
    pub max_values: usize,          // 1_000_000 values inside objects
    pub max_page_depth: usize,      // 32
    pub max_pages: usize,           // 2_000
    pub max_inflate_bytes: usize,   // 256 MiB across the document
    pub max_text_bytes: usize,      // 16 MiB
}

pub struct Document {
    pub pages: Vec<Page>,
    pub metadata: Metadata,         // title, author, producer
    pub problems: Vec<Problem>,     // what could not be used
}

pub struct Page {
    pub number: u32,                // one-based
    pub width: f32,
    pub height: f32,
    pub text: String,               // rows joined with '\n'
    pub items: Vec<TextItem>,       // x, y, size, font, text
}

pub enum PdfError {
    NotPdf,
    Encrypted,
    Malformed { detail: String },
    LimitExceeded { what: &'static str, limit: usize },
}

pub fn load(bytes: &[u8], limits: &Limits) -> Result<Document, PdfError>;
pub fn extract_text(bytes: &[u8]) -> Result<Document, PdfError>; // defaults
pub fn looks_like_pdf(bytes: &[u8]) -> bool;
```

`UnsupportedFilter` was in the sketch and is not in the API: a filter the reader does not
decode is one stream's problem (`Problem::UnsupportedFilter`), and the rest of the document
is still readable. An error is reserved for "there is no document" and for a budget that
protects the process.

### Phases, each shippable

| Phase | Work | Value | Days |
| --- | --- | --- | --- |
| **P1 — harden** | Port the existing parser behind `Limits`; bounded inflate; object/page/text budgets; typed errors; keep `items_to_rows` as `layout::rows`. **Done** — `crates/vn-pdf`, 47 tests. | A safe parser equal to today's, for every application. | 4–5 |
| **P2 — modern layouts** | `/ObjStm` and `/XRef` streams; `/Prev` chains; indirect `/Length`. **Done** — object streams, xref streams, `/Prev` and indirect lengths, with seven fixtures. | Reads what office suites actually emit. | 3–4 |
| **P3 — fonts** | `Differences`, WinAnsi/MacRoman/Standard encodings; widths and a CMap cache were not needed for text. **Done** — base tables, glyph names, `uniXXXX`/`uXXXX`, eight fixtures. | Text that is not mojibake. | 3 |
| **P4 — proof** | A deterministic mutation harness in the gate, a `cargo-fuzz` target, and a limit-respecting property check. **Done** — 2,000 mutations per gate run; the corpus is synthesized because no real document may be committed. | The reason to trust it. | 3–4 |

Roughly **two to three focused weeks** for P1–P3, one more for P4 — and all four have
shipped. P1 alone made the existing code safe and shareable in a week: the old parser
inflated with no limit, which is the defect the crate closed first.

### What it will not do, and should not

- **Not a renderer.** No rasterisation, no forms, no annotations, no signatures, no
  embedded files, no JavaScript. Those are a different program (and a much larger one).
- **No password-protected PDFs in v1.** Refusing with a typed `Encrypted` is honest and
  costs nothing; RC4/AES support would add a crypto dependency and an attack surface for a
  document a person can unlock in the program that produced it.
- **No tax intelligence.** Which line is the VAT is `vn-finance`'s decision and stays
  there; the crate returns text and positions.

### Why it is worth it beyond vn-finance

vn-personal has a document library: a text preview and a full-text search over the
documents it stores is the same crate, and it is the difference between a file manager and
a document manager. That is the second consumer the rule asks for.

## 3. Docker — shipped as a *client*, not a manager

### What vn-personal has today

- `crates/core/src/docker.rs`: argv builders (`ps`, `logs`, `stop`, `start`, `rm`,
  `rmi`, `system prune`) and a total `parse_ps_line` over `docker ps --format json`;
- `crates/host/src/docker.rs`: runs those through the shared runner, maps a permission
  error to a hint, and can stop/remove **every** container on the machine;
- `crates/core/src/apps.rs`: the run flags that make an app container reasonable —
  `--cap-drop ALL`, `--security-opt no-new-privileges`, `--pids-limit`, and published
  ports bound to `127.0.0.1` only.

The argv-as-data discipline is already right. What is missing upstream is the shared
version: validated identifiers, timeouts, output caps, and a surface that cannot express
the dangerous operations by accident.

### The split

```
vn-docker        pure: identifiers, argv, models, parsers          (no I/O)
vn-platform::docker   executes a vn-docker Command through runner  (no shell)
```

`vn-docker` has no dependencies and is testable with a string. `vn-platform::docker` is
the executor, and it is the only part that needs a machine.

### The operations it offers — and the ones it does not

| Safe by default | Needs an explicit variant the caller must write | Deliberately absent |
| --- | --- | --- |
| `ps`, `inspect`, `logs`, `stats` (one-shot), `version`, `info` | `stop`, `restart`, `start`, `remove_container`, `remove_image` | `system prune`, `docker run` with arbitrary flags, `exec`, `cp`, `volume rm`, `network rm` |
| reading state | changing one named object | anything bulk, anything privileged |

A bulk operation is a loop the caller writes over the objects it listed: the module never
offers "stop everything", because that is a product decision with a confirmation in front
of it, not a primitive.

### Security design

1. **No shell, ever.** Every call is an argument vector (`Command::new("docker").args(...)`),
   so a container name cannot become a second command.
2. **Identifiers are validated.** A `ContainerId` is either 12–64 hex characters or a name
   matching `[a-zA-Z0-9][a-zA-Z0-9_.-]{0,63}` — no slashes, no spaces, no leading `-`,
   which also stops an argument from being read as a flag.
3. **Every call has a timeout and an output cap** (for example 15 s and 1 MiB; `logs` is
   line-capped separately), and cancellation is checked between lines.
4. **No elevation.** A permission error becomes a sentence ("your account is not in the
   `docker` group"), never a retry with `sudo`.
5. **No daemon socket, no TLS, no credential.** The module runs the CLI the person already
   has; it does not speak the Engine API, does not read `/var/run/docker.sock` itself, and
   stores nothing.
6. **The container's own policy is not the module's.** `--cap-drop`, `--pids-limit` and
   `127.0.0.1` publishing belong to the application that plans the container
   (`vn-personal`'s `AppPlan`), because they depend on what the container is for. The
   module supplies the argv types; the product supplies the policy.
7. **The honest limit:** on Linux, access to Docker is root-equivalent — a member of the
   `docker` group can mount the host filesystem into a container. No client library can
   make that safe. `SECURITY.md` should say so in those words, and an application that
   offers Docker should say it in its own.

### API sketch

```rust
pub struct ContainerId(String);                 // validated on construction
pub struct Container { pub id, name, image, state: State, status, ports: Vec<Port> }
pub enum State { Running, Exited(i32), Created, Paused, Restarting, Dead, Unknown }

pub enum Command {
    Ps { all: bool },
    Inspect(ContainerId),
    Logs { id: ContainerId, lines: u16 },
    Start(ContainerId),
    Stop { id: ContainerId, timeout_seconds: u8 },
    Restart(ContainerId),
    RemoveContainer(ContainerId),
    RemoveImage(ImageId),
}

impl Command { pub fn argv(&self) -> Vec<String>; }

pub fn parse_ps(json_lines: &str) -> Result<Vec<Container>, DockerError>;
pub fn parse_inspect(json: &str) -> Result<Container, DockerError>;
```

Tests: argv snapshots (an identifier can never become a flag), parser fixtures from
`docker ps --format json`, a fake `docker` executable on `PATH` for the executor (a short
script that echoes its argv), and a refusal test for `"../../etc"`, `"-v"`, `"a b"`.

**Effort:** 4–6 days including the parser, the executor and the fake-binary tests.

### What shipped (M6)

`crates/vn-docker` is the safe vocabulary and `vn-platform::docker` is the executor. The
identifiers are validated once (`ContainerId`, `ImageId`), every allowed operation is one
`Command` with an `argv()`, and the surface is closed: `ps`, `inspect`, `logs`, `stats`,
`version`, `info`, `start`, `stop`, `restart`, `rm`, `rmi` — no `run`, `exec`, `cp`,
`system prune`, volume or network operation. The parsers read `docker ps --format json` and
`docker inspect` into `Container { id, name, image, state, status, ports }`; a missing field
is a default or a typed error.

The executor runs the argv through `runner::capture_with`, which reads the pipes on their
own threads, charges every read to a cap, and kills a child that outlives its deadline. A
permission error becomes `DockerError::Denied` — a sentence, not an elevation. Tests cover
argv snapshots, identifier refusals, both parsers, an exited container, a missing program,
a permission refusal, a timeout and an output flood; the script-based ones run on the Unix
CI job.

**Consumer note:** today it is vn-personal only. It is still worth it because the Docker
code is the most security-sensitive plumbing in that application, and one reviewed client
is better than a growing one-off — but it is honestly a one-consumer module.

## 4. Files and downloads — the highest-value pair, shipped

### 4.1 Safe walk (`vn-platform::walk`)

Every application walks a folder and every one does it differently. The shared walker, as
built:

```rust
pub struct WalkOptions {
    pub max_depth: u8,              // 8
    pub max_entries: usize,         // 100_000
    pub follow_symlinks: bool,      // false
    pub include_hidden: bool,       // true
    pub exclude: Vec<String>,       // .git, node_modules, target
}
pub enum Visit { Continue, Stop }
pub fn walk(root: &Path, &WalkOptions, cancel: &AtomicBool,
            visit: &mut dyn FnMut(Entry) -> Visit) -> WalkReport;
```

`WalkReport` carries the counts, the bytes, every `Skip` with its reason, and the three
ways a walk can end early (`truncated`, `cancelled`, `stopped`). Entries are visited
depth-first in name order, so two runs over one tree produce the same report.

It records a symlink and does not follow it; with `follow_symlinks` it follows only a
target that stays inside the root, and a visited set turns a loop into a skip. It never
yields a device, fifo or socket, and a permission error is a recorded skip with the
operating system's own sentence rather than a failed walk. Hidden means a dot name, and on
Windows also the hidden attribute.

Consumers: finance (corpus, rule packs), personal (library, downloads), ranger (clean
preview already does this by hand with `MAX_DEPTH = 8` and a symlink refusal). The
reference application walks its own data folder on the Tasks page, on a job thread, with
the job's cancel flag.

### 4.2 Download, verify, unpack

vn-launcher's own `PLAN.md` lists downloading, verifying, unpacking and installing as
deliberately deferred — the primitives did not exist there yet, which was the right moment
to put them in the core rather than write them twice. As built:

```rust
// vn-net
let request = Request::new(url, &destination)
    .expecting_sha256(&digest)
    .capped_at(512 * 1024 * 1024);
let downloaded: Downloaded = download(&client, &request, &cancel, |written, total| { /* … */ })?;
// writes a unique .part beside the destination, hashes while writing, verifies, renames,
// and syncs the folder; a failure removes the part and leaves the destination alone

// vn-net::install — the same pipeline ending in an unpack
let unpacked: Unpacked = install_zip(&client, &request, &ArchiveLimits::default(), &cancel, progress)?;

// vn-platform::archive
let unpacked = unpack_zip(&archive, &destination, &ArchiveLimits::default(), &cancel)?;
```

`unpack_zip` refuses: absolute paths, drive letters, `..` components, a backslash escape,
control characters, the characters a Windows file name cannot carry, device names (`CON`,
`NUL`, `COM1`…), names ending in a dot or a space, symlinks, devices, duplicate entries,
case-insensitive collisions (a Windows problem a Linux test must still model), an
unsupported compression method, more than N entries, more than N bytes in one entry or in
total, and a compression ratio above a limit. The budgets are enforced against the bytes
that actually arrive, not the header's claim. It unpacks into a staging folder beside the
destination and renames it into place, so a failure leaves neither a half-installed tree
nor a staging folder.

The one thing a zip cannot express is a hard link: two names for one inode look like two
ordinary files, and are extracted as two ordinary files.

**Delivered:** walk, download, verify and unpack, with 41 unit tests — including a loopback
HTTP server for the download and install paths, and hostile archive fixtures built with the
same crate the reader uses.


## 5. Smaller candidates: shipped or later

| Module | What it is | State |
| --- | --- | --- |
| `vn-platform::git` | `status` (porcelain), `pull`, `clone` as argv; no credentials in argv; root must contain `.git` | **shipped in 0.1.4** |
| `vn-platform::detect` | absolute candidates for a program on `PATH`, honouring `PATHEXT`, absolute entries only | **shipped in 0.1.4** |
| `vn-platform::autostart` | plist/`.desktop`/Startup `.cmd` built with no I/O, then one idempotent writer | **shipped in 0.1.4** — a `.cmd` in the Startup folder instead of the registry, so no FFI and no COM |
| `vn-platform::watch` | a snapshot and diff over one root, feeding the existing `vn_core::debounce` | **shipped in 0.1.4** — polling rather than `notify`: latency is the caller's interval, stated |
| `vn-platform::tray` | one menu model, one event queue, `poll()`; `tray-icon` + `ksni` | later — a platform matrix, and it needs a real desktop session to verify |
| `vn-platform::elevation`, `::power` | is-elevated / on-battery, from the OS's own facts | **shipped in 0.1.4** — procfs, `id -u` and `whoami` SIDs; sysfs, `pmset` and a literal CIM query, behind a short cache |
| **SQLite for Zotero** | a reader for the Zotero database | **no** — a database engine is not a primitive; the app owns that risk |
| **MCP server** | the tool table and transport | stays downstream — a product protocol, not a foundation |

## 6. What must stay downstream

Tax rules, receipt interpretation, the obligation engine; the ranger's rules, findings,
quarantine policy and collectors; the personal assistant's Docker app plans, script
allow-list and library policy; the launcher's catalogue and manifest semantics; every page
and every string. The core provides *safe traversal, parsing and execution*; the products
decide what is worth doing with them.

## 7. Recommended order

| Milestone | Contents | Why this order |
| --- | --- | --- |
| **M4 — files** | `walk`, `download`, `verify`, `unpack_zip` — **done** | unblocks the launcher's install path and removes three hand-written walkers; low risk |
| **M5 — documents** | `vn-pdf` P1–P4 (**done**) | the largest reuse, and the current code had a real decompression-bomb defect to close |
| **M6 — tools** | `vn-docker` (pure) + `vn-platform::docker` executor — **done** | explicitly wanted; one consumer, but the security posture is best centralised |
| **M7 — desktop** | `autostart`, `detect`, `watch`, `elevation`, `power` — **done in 0.1.4**; `tray` still ahead | the last pieces the downstream ports need; each is small and platform-shaped |

Each milestone keeps the gate green, adds its own tests and a `docs/MODULES.md` row.

## 8. Decisions taken, and still open

Taken while building M4:

- **Archive formats** — `zip` only, for now. It is the format the suite's own releases are,
  and the unpack is the security-sensitive half; a second format is a second refusal list.
  `tar.gz` waits until an application actually ships one.
- **Symlinks** — refused by the unpack, never created. The walk records one and follows it
  only with `follow_symlinks`, only inside the root, and only once.
- **A download without a digest** — allowed by the type, because a caller may be fetching
  something whose digest it will check itself; `install_zip` is where a digest belongs, and
  the launcher's manifest has one.

Still open:

1. **PDF scope** — P1–P4 shipped: the reader is bounded, modern layouts and font encodings
   are read, and the gate runs the mutation harness. The remaining work is a corpus of real
   documents, which is an application's to supply because a real invoice is personal data.
2. **Encrypted PDFs** — refused in P1, and still the recommendation: adding RC4/AES would
   add a crypto dependency and an attack surface for a document a person can unlock in the
   program that produced it.
3. **Docker surface** — settled: the safe subset shipped, `run` stays in the application
   because it owns the capability policy.
