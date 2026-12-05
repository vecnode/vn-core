# Upstream candidates: three waves of the core

The first wave of this document answered one question: which downstream functionality is
worth moving into the core? That question is closed — the walker, the archive, download and
install, `vn-pdf`, `vn-docker`, git, PATH detection, autostart, folder watching, elevation
and battery all shipped between 0.1.1 and 0.1.4. The one item still open (a tray icon) is a
desktop-session problem, not a module, and it is not part of any wave.

The second answered the harder one: **what should the core be?** A collection of
*real-time-safe* modules — the code a frame may run, not only the code it may call out to. It
shipped in 0.1.5.

The third, in §10, is the code that reads bytes nobody trusts: bounded parsers that are
partial on purpose and loud about it.

## 1. What changed

Wave one moved out what every application had rewritten. Almost all of it was *outside the
frame*: a walker, an unpacker, a process runner, a Docker client. A window could replace
every one of those modules and still be recognisably the same program.

What a window cannot replace is what it draws with. Every visible row of every frame calls
something to cut a name, flatten a line, decide whether white ink is readable on a tile, or
say "3 days ago". Today those calls land in four different implementations: two disagree
about what a cut looks like, none folds a Portuguese accent, and one of them used bytes where
it meant characters and carried a panic reachable by typing a hex colour. That is the
material of wave two — small, total, bounded functions that the frame calls fifty times a
frame.

Three tests admit a module, and a candidate must pass all three:

1. **Two consumers**, and an interface that names no domain type. Unchanged from wave one.
2. **Pure.** No file, no clock, no thread, no environment, no socket. `xtask audit` already
   refuses those names in `vn-core`; this wave adds the clock, the thread and the hash map
   (§3).
3. **Real-time safe.** Placed in a class that states what it may allocate, what bounds its
   work, and how that is proved (§3).

The first document ended with "the core provides safe traversal, parsing and execution; the
products decide what is worth doing with them". This wave adds the other half: the core also
provides *safe display*, and the products decide what is shown.

## 2. What has shipped

Two waves. The contract for each module is in [`MODULES.md`](MODULES.md) and
[`ARCHITECTURE.md`](ARCHITECTURE.md); the detail lives beside the code rather than here, so this
page stays about what is next.

### 2.1 Wave one — released

| Module | Crate | Since |
| --- | --- | --- |
| Safe file walk, zip unpack, staged install | `vn-platform::walk`, `::archive` | 0.1.1 |
| Download, verify, install as one pipeline | `vn-net::download`, `::install` | 0.1.1 |
| Bounded PDF text | `vn-pdf` | 0.1.2–0.1.4 |
| Docker as data, and one executor | `vn-docker`, `vn-platform::docker` | 0.1.3 |
| Git, PATH detection, autostart, folder watching | `vn-platform::git`, `::detect`, `::autostart`, `::watch` | 0.1.4 |
| Elevation, battery | `vn-platform::elevation`, `::power` | 0.1.4 |

### 2.2 Wave two — the real-time-safe core

Released in **0.1.5**: a `0.x` minor, because the seven modules are new API, and the whole wave
is in the tag's archive.

| Module | Crate | Since |
| --- | --- | --- |
| Text the frame draws, folded search, colour and contrast | `vn-core::text`, `::search`, `::color` | 0.1.5 |
| Human ages, measured durations, a bounded history of samples | `vn-core::time`, `::window` | 0.1.5 |
| Keyed diff, and a CSV with the formula hazard handled | `vn-core::diff`, `::csv` | 0.1.5 |

Wave two adds no dependency, no clock, no thread and no lock — the seventh audit check refuses
the clock, the thread, the lock and the hash map by name — and every module states the class it
belongs to in §3.

### 2.3 Wave three — the honest parser

Released in **0.1.6**: five modules, and §10 carries the account of the wave and of the parser
door it established.

### 2.4 Wave four — one meaning per word

Unreleased: everything below is on `dev`, and §11 carries the argument.

| Module | Crate | Since |
| --- | --- | --- |
| One comparison vocabulary for the two rule languages | `vn-core::compare` | 0.1.7 |
| A record-per-line reader that survives a torn last line | `vn-core::lines` | 0.1.7 |
| Hexadecimal, and the name a digest makes | `vn-core::hex` | 0.1.7 |
| The import hash beside the header facts | `vn-binary` | 0.1.7 |

| Module | Crate | Since |
| --- | --- | --- |
| A bounded report of what a parser could not use | `vn-core::report` | 0.1.6 |
| ISO-8601 parsing, with the offset kept as written | `vn-core::time` | 0.1.6 |
| Shell-style matching that cannot backtrack | `vn-core::glob` | 0.1.6 |
| Body signatures: the hex vocabulary and the `.ndb` line | `vn-signature` | 0.1.6 |
| The shape of an executable, from its header | `vn-binary` | 0.1.6 |

Two of the wave-one modules were argued at length in the first version of this page, and both
arguments held. **`vn-pdf`** (P1–P4) closed a real defect: the finance parser inflated a stream
with `decompress_to_vec_zlib`, which has no limit, so a few kilobytes of hostile PDF could ask
for gigabytes — the crate inflates only through the bounded API and spends one document-wide
budget. **`vn-docker`** shipped as a validated client rather than a manager, because a
container name that can become an argv flag is the most security-sensitive string in the
suite.

The remaining item from wave one is the tray. It stays where it is: `tray-icon` and `ksni`
need a real desktop session to verify, which makes it a `vn-platform` feature and not a
`vn-core` module.

## 3. What "real-time safe" means here

The suite already makes one promise about the frame: nothing drawn on the UI thread blocks,
and `xtask audit` enforces part of it (`ARCHITECTURE.md` §4). That promise is about what the
frame *calls out to* — no file, no process, no socket. It says nothing about the code the
frame *runs*, which is where a frame quietly loses a millisecond per row and nobody calls it
a bug.

This wave states the second half. Every module is placed in one of three classes.

| Class | Called | May allocate | Bounded by | How it is proved |
| --- | --- | --- | --- | --- |
| **F — frame** | per visible row, per frame | **no**; `Cow::Borrowed` whenever nothing changes | the one item | a test asserting `matches!(value, Cow::Borrowed(_))` — a borrowed value cannot have allocated |
| **P — poll** | per tick or per scan | only into a buffer the caller passed | a `cap` argument | `Vec::capacity()` unchanged across pushes, and a hostile input ten times over the cap |
| **A — action** | per user action | yes | a `cap` argument | a test at ten times the cap |

A class is a promise about the *worst* input, not the common one. "No allocation" in class F
means a caller may run it inside a paint pass without a heap in the loop; it does not mean the
function refuses to allocate when a string genuinely has to be cut — it means a cut returns
`Cow::Owned` and the borrowed fast path is the one that gets tested.

Beyond its class, every module in `vn-core` keeps five rules, each one checkable rather than
aspirational:

1. **No clock.** `std::time::{Instant, SystemTime}` is refused. A timestamp is a parameter,
   which is what makes `describe_age(now, then)` testable and what keeps a golden test from
   turning into a flaky one.
2. **No thread, no lock.** `std::thread` and `std::sync` are refused. Nothing in the
   vocabulary is shared between threads, so there is nothing to lock.
3. **No hidden order.** `HashMap` and `HashSet` are refused in anything that produces output.
   Order comes from `Ord`, which is also what makes two runs over one tree produce the same
   report.
4. **No panic.** `unwrap`, `expect` and `panic` are already denied; the rule extends to
   indexing: a slice of untrusted text is bounded before it is indexed, or it is not sliced.
5. **No dependency.** The tables a module needs — diacritics, combining marks, the bidi
   control set — are written out. A dependency in `vn-core` is inherited by every
   application, including the two that promise no network.

The seventh check `xtask audit` now runs enforces rules 1–3, so a module that reaches for
the clock fails the gate rather than the review.

## 4. The shortlist

| # | Module | What it is | What exists downstream today | Consumers | Class | Effort |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | `vn_core::text` | elide, one line, display-safe, shorten path | **three** truncation rules — launcher adds `…`, finance cuts silently, ranger carries a flag; no bidi treatment anywhere | 4 | F | 2 d |
| 2 | `vn_core::search` | case and diacritic folding, match ranges | 4 hand-written `trim().to_lowercase().contains()` chains; **none folds accents** | 4 | F | 3 d |
| 3 | `vn_core::color` | sRGB value, luminance, WCAG contrast, ink, mix | `vn-launcher/core/color.rs` (190 lines, with a regression test for a panic reachable by typing); 4 `theme.rs` copies of the same arithmetic | 4 | F | 1.5 d |
| 4 | `vn_core::time` (age, duration) | `Age`, `AgeUnit` and `Elapsed` as `Display` | `describe_age` duplicated in ranger and launcher — **with opposite argument order**; ad-hoc `age / 86_400` day counts elsewhere | 3 | F | 1 d |
| 5 | `vn_core::window` | fixed-capacity history, EMA, rate | ranger `Timeline` (VecDeque, cap 500); personal `OutputState` (cap 5 000) | 3 | P | 2 d |
| 6 | `vn_core::diff` | keyed, ordered, capped set diff | ranger `diff.rs` (identity is pid **and** start time); finance `rollover` | 3 | P | 2.5 d |
| 7 | `vn_core::csv` | RFC 4180 writer, formula neutralisation, bounded parser | ranger `timeline::quote` quotes `, " \n \r` only — a cell starting `=` is exported verbatim | 2–3 | A | 2.5 d |

Roughly **two weeks** of focused work, split into four releases. The order in §8 is by
value density, not by size: the three cheapest modules are the three with four consumers.
All seven shipped in **0.1.5**; what is left is the downstream ports.

## 5. The modules

### 5.1 `vn_core::text` — the string the frame draws

**Shipped in 0.1.5.** `elide`, `elide_middle`, `one_line`, `safe`, `shorten_path`, five
functions and no type.

#### What exists today

- `vn-launcher/crates/core/src/release.rs` cuts a long release name and appends `…`.
- `vn-finance/crates/core/src/receipt.rs` cuts a description at 300 characters and appends
  nothing, so a person cannot tell a short field from a clipped one.
- `vn-ranger/crates/core/src/model.rs` carries a `truncated` flag beside the value, because a
  reader needs to know what the scanner did not read.
- No crate in the suite removes U+202E, a zero-width character or a control byte before a path
  or a finding reaches the screen.

The launcher's own colour parser is the cautionary tale for this module. `Color::parse`
sliced `#€€` by byte and panicked, and it now carries a regression test naming the exact
inputs that used to reach it: a value from a catalog file a person edits by hand. Every
display helper that writes `&text[..n]` is one keystroke from the same bug.

#### The shape

```rust
pub fn elide(text: &str, max_chars: usize) -> Cow<'_, str>;          // cut, "…" at the end
pub fn elide_middle(text: &str, max_chars: usize) -> Cow<'_, str>;   // cut, keeping the file name
pub fn one_line(text: &str) -> Cow<'_, str>;                         // a table cell, never two lines
pub fn safe(text: &str) -> Cow<'_, str>;                             // no bidi, no zero width, no control
pub fn shorten_path(path: &str, home: &str) -> Cow<'_, str>;         // home is a parameter, not a call
```

Four rules the implementation keeps, and a test for each:

1. **A cut is a character boundary.** Counting is by `char`, never by byte.
2. **A cut does not leave a mark behind.** A trailing zero-width joiner is dropped, and a
   middle cut never starts on a combining mark — otherwise the ellipsis wears the accent.
3. **The common case does not allocate.** A string that already fits is returned borrowed,
   and that is the class-F proof.
4. **`safe` removes what lies, and `one_line` removes structure.** The two are separate
   functions because a receipt keeps its newlines and a table cell does not; a row draws
   `one_line(safe(value))` and both fast paths borrow.

`shorten_path` is a text function, not a filesystem one: it takes the home directory as an
argument and compares the prefix exactly, refusing `C:\Users\bob2` as a child of
`C:\Users\bob` by checking the separator. A caller on a case-insensitive volume passes the
spelling the volume itself reports.

#### What it does not do

No grapheme clusters — there is no dependency to segment them, so the combining-mark table
covers the marks a Latin-script application meets and a script outside it degrades to "an
accent may be separated", never to a panic. No width measurement: how wide a character draws
is the toolkit's question, and `vn-ui` already asks egui.

### 5.2 `vn_core::search` — finding a Portuguese word

**Shipped in 0.1.5.** `Query`, `find`, `fold` and `Hit`: a builder, a scan and a range.

#### What exists today

Four applications filter a list by a query, and every one of them does the same three things:
trim, `to_lowercase`, `contains`.

- `vn-launcher/crates/ui/src/views/mod.rs::filtered` — name, id, tagline and repo slug;
- `vn-personal/crates/ui/src/pages/apps.rs` — title, author and tags of the library;
- `vn-ranger/crates/ui/src/views.rs` — findings, by rule, subject and evidence;
- `vn-finance` — pack and receipt search, with the same shape.

None of them folds a diacritic. In a Portuguese suite that is a defect a person meets on the
first day: typing `acao` finds nothing, and `ação` finds nothing if the document was stored
with a different composition. It is also the one place where the core can be *better* than
the four implementations rather than merely equal.

#### The shape

```rust
pub struct Query { /* folded once per keystroke, capped at 64 bytes */ }
pub struct Hit { pub at: Range<usize>, pub whole_word: bool }   // range in the ORIGINAL string

impl Query {
    pub fn new(raw: &str) -> Self;
    pub fn is_empty(&self) -> bool;
}

pub fn find(haystack: &str, query: &Query) -> Option<Hit>;
pub fn fold(raw: &str) -> Cow<'_, str>;
```

`fold` lowercases and strips the accent, and it is **for matching only**. `vn-finance` already
tests that "an accent stripped is a different sentence", and that stays true: a quotation, a
stored value and a receipt keep their bytes. Only the comparison is folded.

The returned range points into the original string, so a caller can highlight the match
without translating indices back — which is the part every hand-written filter gets wrong
when it lowercases first and slices the original after.

#### The contract

Class F. `fold` borrows when there is nothing to change, and `find` allocates nothing at all:
the automaton is built in `Query::new`, once per keystroke, and capped at 256 characters so a
pasted megabyte cannot buy a megabyte of table. The scan is Knuth–Morris–Pratt over folded
characters, so a haystack of four thousand `a`s costs one pass rather than sixteen million
steps, and the range it returns points into the original string. The folding table is a
`match` over the Latin letters the suite meets (`á à â ã ä å`, `ç`, `é è ê ë`, `í ì î ï`, `ñ`,
`ó ò ô õ ö`, `ú ù û ü`, `ý ÿ`), written out because `unicode-normalization` is a dependency
the whole suite would inherit.

Effort: 3 days, most of it the table and its tests.

### 5.3 `vn_core::color` — the colour that decides its own ink

**Shipped in 0.1.5.** One type, five functions and a `Display`.

#### What exists today

`vn-launcher/crates/core/src/color.rs` is 190 lines that parse `#rrggbb`, expand `#rgb`,
compute relative luminance, pick black or white ink, and mix two colours. It is careful and
tested — including the multi-byte panic above.

The other three applications do not have that file. Each has a `theme.rs` with its own
`luminance` and `contrast` functions, its own threshold, and its own idea of what "readable"
means; the four copies differ in the fourth decimal and in one comparison operator. A
palette test in one application therefore proves nothing about the same palette in another.

#### The shape

```rust
pub struct Rgb { pub r: u8, pub g: u8, pub b: u8 }

impl Rgb {
    pub fn parse(text: &str) -> Option<Self>;       // "#rrggbb", "#rgb", with or without '#'
    pub fn luminance(self) -> f32;                  // ITU-R BT.709, 0.0..=1.0
    pub fn contrast(self, other: Self) -> f32;      // WCAG 2.x, 1.0..=21.0
    pub fn ink(self) -> Self;                       // black or white, whichever wins
    pub fn mix(self, other: Self, t: f32) -> Self;  // t is clamped
}

impl fmt::Display for Rgb;                          // "#rrggbb", written without allocating
```

Class F, and trivially so: `Rgb` is `Copy` and every function is arithmetic on three bytes.
The conversion to `egui::Color32` is a caller's line, and it is left for the change that needs
it: `vn-ui` has no `vn-*` dependency today — its luminance and contrast helpers are test-only
— so adding an edge for a bridge nothing calls yet would be a dependency bought with no
consumer. `ink` returns one of the two extremes on purpose; a theme that wants a near-black
substitutes it *after* the decision, which is what stops four themes from making the decision
four ways.

#### Why it is more than a tidying

The `ink()` decision is a contrast guarantee, and a guarantee stated four times is a
guarantee that will disagree with itself. With this module the assertion becomes one test the
suite can make about any brand: for every tile colour, `contrast(ink)` is at least 4.5. That
is a claim a reader can check, and it is the kind of claim this repository exists to make.

Effort: 1.5 days.

### 5.4 `vn_core::time` — age and elapsed, as `Display`

**Shipped in 0.1.5.** `Age`, `AgeUnit` and `Elapsed`, added to the module that already held
the civil arithmetic.

#### What exists today

`describe_age` exists twice, and the two copies cannot be swapped for one another:

- `vn-ranger/crates/core/src/time.rs` takes `(now, then)` and writes "5 seconds ago",
  "3 days ago", "2 months ago";
- `vn-launcher/crates/core/src/time.rs` takes `(then, now)` — **the opposite order** — and
  writes "5 min ago", "3 d ago", "2 w ago".

So the same call shape means opposite things depending on which crate it came from. The
launcher's copy has a granularity the other does not (weeks), and ranger's has a defect the
other does not: at 360 days it divides by 365 and prints **"0 years ago"**. Neither is wrong on
purpose; both are a function that was easier to write again than to find.

Elsewhere the arithmetic is inlined: a rule in `vn-ranger/crates/core/src/rules.rs` builds
"Started: 3 day(s) ago" by hand, and the finance agenda counts days with its own helper.

#### The shape

```rust
pub enum AgeUnit {
    JustNow, Seconds(u64), Minutes(u64), Hours(u64),
    Days(u64), Weeks(u64), Months(u64), Years(u64),
}

impl Age {
    pub fn between(now_unix: i64, then_unix: i64) -> Self;   // (now, then), as spoken
    pub fn unit(self) -> Option<AgeUnit>;                    // None = never recorded
    pub fn is_future(self) -> bool;
}
impl fmt::Display for Age;       // "just now", "3 days ago", "in 2 hours", "unknown"
impl fmt::Display for Elapsed;   // "340 ms", "1.4 s", "4m 05s", "1h 30m", "2d 06h"
```

`AgeUnit` is why `Age` is a type and not a `String`: a sentence is language, and a window whose
copy is Portuguese matches the bucket and writes its own. The English `Display` is for a log or
a report, and it is one option rather than the only one.

`Elapsed` counts milliseconds, because that is what the applications actually measure — an
`elapsed_ms: u64` in a scan report, a job record, a connectivity probe. A whole-second duration
would report a 340 ms scan as "0s".

Two rules the old copies disagreed on, settled once:

1. **A `then` of 0 is "never recorded", not 1970.** Ranger encodes it; the launcher does not,
   and would print "56 y ago" for a file whose file system reports no modification time.
2. **A future timestamp reads forwards** — "in 2 hours" — instead of collapsing to "just now".

Class F: both are `Display` values that write into the caller's buffer, and `between` takes
both timestamps because nothing here reads a clock. `i64::saturating_sub` means the extremes of
the type produce a very old age rather than a wrapped one that reads as the future.

Effort: 1 day.

### 5.5 `vn_core::window` — the bounded history

**Shipped in 0.1.5.** `Window`, `Ema` and `Rate`.

#### What exists today

`vn-ranger/crates/core/src/timeline.rs` keeps the last 500 events in a `VecDeque` with a
capacity field it enforces by hand. `vn-personal/crates/ui/src/world.rs` keeps a log with
`CAP = 5_000` and a `visible()` that allocates a `Vec<&LogEntry>` on every frame — a class-F
violation in the module that draws the log pane. Finance and the launcher each hold a small
history for a figure on a page.

Four bounded queues, four eviction rules, and one of them allocates per frame.

#### The shape

```rust
pub struct Window<T> { /* one VecDeque, sized in `new` */ }

impl<T> Window<T> {
    pub fn new(capacity: usize) -> Self;   // the only allocation
    pub fn push(&mut self, sample: T) -> Option<T>;   // returns what it evicted
    pub fn len(&self) -> usize;  pub fn is_full(&self) -> bool;
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &T>;
    pub fn last(&self) -> Option<&T>;
}

impl<T: Sample> Window<T> {
    pub fn mean(&self) -> Option<f64>;
    pub fn max(&self) -> Option<f64>;   // f64, because f32 has no Ord
}

pub struct Ema { /* alpha, one value */ }     // one number that follows a series
pub struct Rate { /* counter + elapsed millis */ }   // per second, from the caller's clock
```

A capacity the caller passes, not a `const N`: a window of parsed records is as reasonable as a
window of percentages, and a const parameter would force `Copy` on every sample. The price is
one allocation, paid in `new` and never again — the test pushes 10 000 samples into a window of
60 and asserts the allocation is unchanged, which is the class-P proof rather than a claim.

`Sample` is the crate's own trait rather than `Into<f64>`: the standard library does not
convert a `u64` to `f64` because the conversion is lossy above 2^53, and a `u64` byte counter
is exactly what a download window holds. `usize` is deliberately not a `Sample` — its range
depends on the target's pointer width, so the same program would average a different range on a
32-bit and a 64-bit build.

`Ema` ignores a non-finite sample instead of folding it in: one NaN reading from a counter that
divided by zero must not poison the rest of the series.

`Rate` takes the counter and the elapsed milliseconds from the caller, so the type reads no
clock; a counter that goes backwards is a restarted transfer and re-bases rather than reporting
a negative speed.

Effort: 2 days.

### 5.6 `vn_core::diff` — what changed between two observations

**Shipped in 0.1.5.** `Change<K>`, `DiffReport`, `DiffError` and `diff_by`.

#### What exists today

`vn-ranger/crates/core/src/diff.rs` compares two process snapshots and gets the hard part
right: a process is identified by its pid **and** its start time, because the operating system
reuses a pid. A reused pid with a different start time is a new process, not a changed one.

The *mechanism* is the part worth replacing: two `HashMap`s are built per diff, and the result
is sorted afterwards. That is two allocations over every process on the machine, on every poll,
plus a sort — and the ordering only holds because of the final sort, which is a property of that
function rather than of the approach.

`vn-finance/crates/store/src/rollover.rs` compares two sets of rules with its own loop, a
different definition of "changed", and no cap. The launcher compares an installed set against
a catalogue, and personal compares container and model lists — three more shapes of the same
question, each with its own answer to "what does changed mean".

#### The shape

```rust
pub enum Change<K> {
    Added   { key: K, after: usize },
    Removed { key: K, before: usize },
    Changed { key: K, before: usize, after: usize },
}

pub struct DiffReport { pub truncated: bool }
pub enum DiffError { Unsorted { side: Side }, Duplicate { side: Side } }

pub fn diff_by<T, K: Ord>(
    before: &[T],
    after: &[T],
    key: impl Fn(&T) -> K,
    same: impl Fn(&T, &T) -> bool,
    cap: usize,
    out: &mut Vec<Change<K>>,
) -> Result<DiffReport, DiffError>;
```

The caller supplies identity (`key`) and equality (`same`), which is the whole of the domain
question and none of the algorithm. What the module adds is the shape of the answer: an index
into each side, so the caller reads `&before[change.before()]` rather than cloning every changed
item into the result; and an order that comes from the merge rather than from a sort at the end.

**Both lists must be sorted by the key**, which is why the function can be a merge — one pass,
no `HashMap`, no allocation of its own. Input that is not sorted, or that repeats a key, is a
typed error naming the side, and it is returned *before* anything is written: a refused diff
leaves the caller's buffer untouched.

Class P: the output goes into the caller's `Vec`, so a poll reuses its buffer, and `cap` stops a
machine with 10 000 new processes from building 10 000 rows for a panel that shows twelve. The
cap counts what this call added, so a buffer kept between polls is not punished for its history.

Effort: 2.5 days, most of it the ordering and cap tests.

### 5.7 `vn_core::csv` — the file a person opens somewhere else

**Shipped in 0.1.5.** `write_row`, `parse`, `Row`, `Policy`, `Formula` and `CsvError`.

#### What exists today

`vn-ranger/crates/core/src/timeline.rs` writes a CSV by hand: a header constant, a `quote`
that adds quotes around a field containing `,`, `"`, `\n` or `\r`, and a `join(",")`. It is
correct RFC 4180 and it is still exploitable, because quoting is not the threat model a
spreadsheet has.

A cell whose text begins `=`, `+`, `-` or `@` is a **formula** when Excel or LibreOffice
opens the file. `=cmd|' /C calc'!A0` is the classic demonstration; the export path here is a
scan result whose subject is a file name, and a file name is a string an attacker chooses.
The history of CSV injection is a history of exports that were textually correct.

#### The shape

```rust
pub enum Formula { Neutralise, Refuse }
pub struct Policy { pub formula: Formula, pub max_rows: usize, pub max_bytes: usize }

pub fn write_row(out: &mut String, cells: &[&str], formula: Formula) -> Result<(), CsvError>;
pub fn parse<'a>(text: &'a str, policy: &Policy) -> Result<Vec<Row<'a>>, CsvError>;
```

`Neutralise` prefixes a leading `'` to a cell that would be read as a formula, which is what
Excel and LibreOffice both treat as literal text; `Refuse` is for a caller that would rather
drop the row and say so, and it names the column while leaving the buffer exactly as it was.
The policy is a **parameter**, because a default nobody chose is the defect this module exists
to remove, and the chosen default is `Neutralise`: a visible apostrophe is better than a
silently missing row.

The `-` case is where a careless rule does damage. `-3.50` is a number a finance export must
keep as a number; `-2+3` is an expression that evaluates. So a leading `-` is neutralised only
when what follows is not a plain number — digits, a decimal point, an exponent. The rule errs in
one direction only: it may neutralise `-1e+5`, and it never lets an expression through.

`parse` is bounded and borrowed: a cell is a `Cow<str>` into the input unless the field had a
`""` escape, which is the one case that is not a contiguous slice. It accepts `\n`, `\r\n` and a
bare `\r`, refuses a quote that does not start a field, and checks `max_bytes` before reading
and `max_rows` while parsing.

Class A. Effort: 2.5 days.

## 6. Considered and refused

| Candidate | Why not |
| --- | --- |
| `vn_core::money` — integer cents, basis points, pt-PT formatting | One consumer, and the formatting is `Intl.NumberFormat('pt-PT')` byte for byte: locale and tax law, not a primitive. The finance crate keeps it, with its golden fixtures. |
| Table and column layout | `egui_extras` is already a dependency in three applications, and how wide a column is belongs to `vn-ui`. The data half of a table is module 2 (fold) and a stable order. |
| A pure `path` module | There is no naive `starts_with` on paths anywhere in the four trees — the discipline already exists. The display half is `text::shorten_path` and `text::elide_middle`. |
| `tray` | Unchanged from wave one: a session problem in `vn-platform`, verified by running a desktop, not by a unit test. |
| An `ids` module — validated container names, slugs, asset names | `vn-docker` already owns the one place where an identifier becomes an argument, and it is the only place that needs it. |
| A bounded YAML subset | `vn-ranger` reads sigma rules in YAML. That is one product's dialect, and a hand-written YAML in the foundation is a parser with no owner. If a second product needs YAML, take a maintained crate and argue it. |
| `SHA256SUMS` parsing | Sixty lines and one consumer: it belongs inside `vn-net::install` as a private function, not in the vocabulary. |
| An extension → kind table | Tested and refused. The three "extension" lists in the suite do different jobs — which signature database format to read, which script belongs to this host, which archives can be unpacked. There is no shared vocabulary, so there is no module. |

## 7. What stays downstream

Unchanged, and worth restating because this wave touches drawing: the tax rules, the receipt
interpretations, the obligation engine; the ranger's rules, findings, quarantine policy and
collectors; the personal assistant's app plans, script allow-list and library policy; the
launcher's catalogue and manifest semantics; every page, every screen, every string.

A module in this wave returns *text, a colour, a range or a list of changes*. What those
mean, in which language they are shown, and in what order a person should read them is the
product's decision, made one layer up.

## 8. Order and milestones

| Milestone | Contents | Why this order | State |
| --- | --- | --- | --- |
| **N1 — the string** | `text` | four consumers, two days, and the module the other three build on | **shipped in 0.1.5** |
| **N2 — finding it** | `search`, `color` | a Portuguese filter and a readable tile are the two things a person sees on every page | **shipped in 0.1.5** |
| **N3 — watching it** | `time`, `window` | the two bounded histories and the two human descriptions; both are small, and one of them is where the counters a frame draws live | **shipped in 0.1.5** |
| **N4 — handing it over** | `diff`, `csv` | the two modules that produce a file somebody else opens, and the one that needs its policy argued | **shipped in 0.1.5** |

Each milestone keeps the gate green, adds its own tests, a `MODULES.md` row and a
`CHANGELOG.md` entry. None of them adds a dependency.

## 9. Decisions

Taken for this wave:

1. **Class F means "no allocation on the common path", not "never allocates".** A `Cow` that
   borrows when the value already fits is provable with a test; refusing to allocate when a
   string genuinely must be cut would mean truncating nothing, which is worse.
2. **`csv` neutralises by default and refuses on request.** The policy is a parameter so that
   an application that would rather drop a row can say so, but the default is the safe one.
3. **`money` stays in `vn-finance`.** The two-consumer rule is not suspended for a module
   that happens to be about numbers.
4. **`Age` is a type, and English is only its `Display`.** A sentence is language; a window
   whose copy is Portuguese matches `AgeUnit` and writes its own. The other two copies this
   replaced both hard-coded the sentence, which is why neither could be used from the other.
5. **`diff` takes sorted input and refuses it otherwise.** Sorting inside would allocate a
   scratch list per poll; sorting silently is a wrong list that looks like "nothing changed".
   The caller sorts, and an order it did not honour is a typed error naming the side.
6. **A leading `-` is a formula only when it is not a number.** `-3.50` is a figure a finance
   export must keep, `-2+3` is an expression. The rule errs towards neutralising, never
   towards letting an expression through.
7. **The wave ships as one tag, not seven patches.** The modules were designed, reviewed and
   tested together; a downstream that wants one of them takes the whole vocabulary, and seven
   tags would ask it to resolve seven versions of one graph.

Still open:

1. **The fold table's breadth.** Latin-1 plus Portuguese is written out today. A second
   wave of languages would need a generated table — still no dependency, still no clock.
2. **`text::safe` and logging.** It removes what deceives a *screen*. Whether the log should
   store the raw string or the safe one is an application's decision; this module only
   guarantees the drawn half.
3. **The first downstream port.** Which of the seven an application reaches for first is the
   real test of the wave. `PORT-PLAN.md` starts with the launcher, which already truncates
   release notes and measures a download rate — two of the seven, on its first screen.

## 10. Wave three — the honest parser

Wave two moved the code a frame runs. Wave three is the other half of the same idea: **the code
that reads bytes nobody trusts**. A document, a signature database and a checksum file are all
chosen by whoever sent them, and a parser reading one has to be partial on purpose and loud
about it — never quietly partial, which is what three of the four applications are today.

### 10.1 The door

Wave two's test was two consumers, no domain type, a stated class. That test admits almost
nothing that is left: the scan found **two** modules with two real consumers and **three** with
one. So this wave adds a second door, and only for parsers of hostile bytes:

> A parser crate is admitted when the format is public, the input is attacker-controlled, and
> the product must not be the only thing standing between the two.

The precedent is `vn-pdf` — one consumer, argued on merit, and worth it because an application
that reads a document should not own its own inflate bomb. The obligations are the ones that
made `vn-pdf` work, and they are not optional:

1. **Pure.** Bytes in, facts out. No file, no clock, no thread, no environment.
2. **Bounded in the type.** A `Limits` with every budget, spent while reading; caps are
   arguments, never constants.
3. **Total.** No panic, no `unwrap`, no slicing untrusted bytes before the bounds are known,
   saturating arithmetic.
4. **A report.** What it could not use goes in a [`Problems`](crates/vn-core/src/report.rs), not
   in prose the application appends afterwards.
5. **A proof.** A synthesised corpus, a mutation harness in the gate, a `cargo-fuzz` target.
6. **One dependency at most**, argued in `THIRD-PARTY-NOTICES.md`, as `miniz_oxide` is for
   `vn-pdf`.
7. **No policy.** Severity, verdicts, quarantine and every string stay in the product.

### 10.2 The shortlist

| # | Module | What it is | Evidence | Consumers | Class | State |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | `vn_core::report` | `Problems`: bounded, deduplicated, `truncated`, a sentence per problem | `vn-pdf` typed enum + `Vec<Problem>`; ranger `notes: Vec<String>`; the launcher **silently skips** a malformed checksum line | 3 | A | **shipped in 0.1.6** |
| 2 | `vn_core::time::parse_iso` | `DateParts` as written, `to_unix` with the offset applied, `is_valid_civil` for the strict question | finance parses a date and stops; the launcher parses an instant and refuses anything shorter; both accept 31 February | 2 | F/A | **shipped in 0.1.6** |
| 3 | `vn_core::glob` | `*` and `?`, case-insensitive, two-pointer — a pattern cannot backtrack | ranger's own, with the "no regex in a pack" argument already written beside it | 1 + rule | F | **shipped in 0.1.6** |
| 4 | `vn-signature` (crate) | `.ndb` lines, the byte-pattern engine (`??`, `{n}` gaps, alternatives), offsets, under a `Limits` | ranger `content/pattern.rs` and `content/ndb.rs`, ~30 KB, already well tested | 1 | P | **shipped in 0.1.6** |
| 5 | `vn-binary` (crate) | PE/ELF/Mach-O header into `Structure`: sections, writable-and-executable sections, imports, entropy, appended bytes, signature blob | ranger `native/structs.rs`, with `object` already a dependency there | 1 | A | **shipped in 0.1.6** |

Items 1–5 shipped. Items 1–3 are pure vocabulary and belong here under the existing rules; 4–5
were admitted through the parser door, and whether that was the right door is the port's
question (§10.4).

### 10.3 The five that shipped

**`vn_core::report`.** The three existing answers disagree in the way that matters: `vn-pdf`
carries a typed enum with payloads and a `sentence()`, ranger appends prose to a `Vec<String>`,
and the launcher's `Checksums::parse` skips a malformed line and then reports "not in the
checksums" — a different sentence from the true one. The shared piece is the *collection*, not
the enum: a kind (`&'static str`, so each crate keeps its own vocabulary), a sentence, a
capacity, and a count of what was dropped. Deduplication is the feature a long document needs:
one unmapped font on five hundred pages is one problem, not five hundred.

**`vn_core::time::parse_iso`.** `vn-core` could format an ISO timestamp and not read one, which
is why two applications wrote a parser each: the finance one read a date and stopped, the
launcher one read an instant and refused anything shorter than a full timestamp. The shared
function reads both shapes, keeps the offset as written (`DateParts::offset_seconds`) instead of
folding it into the fields, and applies it only in `to_unix`. Two leniencies are stated rather
than hidden: a day is accepted from 1 to 31, because real exports contain 31 February, and
`is_valid_civil` is the strict check for a caller that needs the calendar. It never allocates and
never panics; a table of hostile strings and every truncation of a valid one are in its tests.

**`vn_core::glob`.** The two-pointer matcher ranger wrote for its rule vocabulary, moved into
the vocabulary whole. It matches the entire text, folds ASCII case, and walks byte offsets one
character at a time, so it allocates nothing and a pattern full of stars cannot backtrack
exponentially. One contract is stated rather than implied: a star crosses a path separator,
because this is a matcher over text and "under this folder" is what a rule means.

**`vn-signature`.** The parser door's first tenant. `Pattern::compile` reads the hex vocabulary
under a `Limits` and refuses with the byte offset that caused the refusal; `find` matches under a
`Budget`, so a gap followed by a gap ends instead of hanging; `parse_line` reads one `.ndb` line,
and `parse_library` keeps the good lines while reporting each bad one through `Problems` — a typo
in one line does not disable nine hundred signatures. The crate is pure, has no `unsafe`, is
covered by the layers audit and its only dependency is `vn-core`.

**`vn-binary`.** The second tenant, and the one that changed the dependency list: `object` is the
maintained Rust reader for PE, ELF and Mach-O, and writing one here would be a parser nobody
reviews. The crate is the bounded summary — format, machine, bits, entry, sections with their
flags, imports, entropy, appended bytes — capped by `Limits`. One claim is deliberately narrower
than it looks: a Mach-O section's flags describe its kind, not its protection, so it is reported
executable when it holds code and never reported writable.

### 10.4 What the port will tell us

Every item on this wave's shortlist shipped, including the two that were argued against: they
make the foundation broader than "a desktop vocabulary", and only a real consumer can say whether
that was right.

The test is the port. If ranger takes a 0.1.6 tag and deletes its own `pattern.rs`, `ndb.rs`,
`structs.rs` and `glob`, the case was real. If it keeps them, the crates are a second
implementation rather than the only one, and the next wave moves them back into the product. The
same question applies to `report` and `parse_iso`, which have three and two consumers
respectively: a module that nothing consumes is a module that will drift.

There is one thing this wave has already bought regardless of the port, and it is the reason the
parser door exists: the four parsers now sit behind one gate, with the same `Limits`, the same
`Problems`, the same refusal discipline and — from here — the same fuzz target. A defect found
once is fixed once.

## 11. Wave four — one meaning per word

### 11.1 The finding

Two applications in the suite let a person write rules in a file: vn-finance evaluates a tax
pack's conditions over a profile, ranger evaluates a security pack's predicates over a machine.
Both are untrusted data evaluated without building a property path — the same discipline, written
twice — and they disagree about the most basic word in the language:

| | `vn-finance` `conditions.rs` | `vn-ranger` `pack/evaluate.rs` |
| --- | --- | --- |
| `eq` on text | **exact** (`actual == expected`) | **`eq_ignore_ascii_case`** |
| `ne` against an absent field | **true**, documented as load-bearing | plain negation |
| operators | `Eq, Ne, In, Gt, Gte, Lt, Lte, Exists` | `+ Prefix, Suffix, Contains, Glob, Under` |
| validation | `is_condition_op`, 12 named fields | `FieldKind` with `accepts` |

A pack written for one product and pasted into the other silently changes meaning, and nothing
warns. This is the same class of defect as `describe_age`'s opposite argument order, one level
up: not a function written twice, but a *language* written twice.

### 11.2 The shortlist

| # | Module | What it is | Consumers | Class | State |
| --- | --- | --- | --- | --- | --- |
| 1 | `vn_core::compare` | `Op`, `Value`, `Kind`, `Rule`; `Case` and `Missing` as explicit policies; `under` | finance conditions, ranger packs | F | **in 0.1.7** |
| 2 | `vn_core::lines` | a record-per-line reader generic over the caller's parser, reporting through `Problems` | finance `read_jsonl`, ranger journal, personal's log | A | **in 0.1.7** |
| 3 | `vn_core::hex` | lowercase encode/decode, `short(digest, n)` — the name a digest makes | ranger `EntryId`, finance document names | F/A | **in 0.1.7** |
| 4 | `vn_binary::import_hash` | the import hash as a header fact, beside sections and entropy | ranger `family_hash` | A | **in 0.1.7** |

No new dependency: 1–3 are `vn-core`, and 4 reuses `sha2`, already in the graph through
`vn-platform::hash`.

### 11.3 The one design decision that matters

`eq` case-insensitive is **not a second operator**. It is `eq` with `Case::Folded`, and a pack
that means it says it. The alternative — two operators called `eq` and `eq_fold` — would have
left the mistake available: a pack still has to remember which one its product meant. Making the
policy a field of the rule means the migration from either product is a visible diff, and a pack
that does not say is exact, which is the safe default.

The same reasoning puts `Missing` in the rule: finance's `ne`-is-true is a *filing* rule, not a
language rule, and it belongs in the data where a reader can see it.

### 11.4 What the wave bought

- One comparison, so `eq` means one thing.
- One log reader, so "the last line was torn" is one sentence and not three behaviours.
- One hex encoding, so a name built from a digest is provably only `[0-9a-f]`.
- One import hash, next to the header facts it is derived from.

### 11.5 What it refuses

Unchanged from §6, and worth restating for this wave: `money` (third time — one consumer, and
pt-PT formatting is locale and tax law), NIF validation, a file-name sanitiser (only finance has
one, and the other two use content-derived names instead, which is why `hex` exists and that does
not), `add_months` (finance only), YAML, SHA256SUMS, and signed rule packs until a second product
signs something.

## 12. Wave five — what the four ports proved

The ports are done. Four applications now take one exact tag (`v0.3.0`) and ship their own
patch: **vn-launcher 0.1.3**, **vn-personal 0.1.4**, **vn-finance 0.1.8**, **vn-ranger 0.1.9**.
Together they deleted roughly **13 400 lines** of foundation and added back about **4 400**,
most of it adapters where a product's policy genuinely differs.

### 12.1 What the ports took

| Module | Taken by | Evidence |
| --- | --- | --- |
| `vn_ui::theme` (`Theme`, `TypeScale`, `Spacing`, `Radii`) | all four | each application's `theme.rs` is gone; the brand is the only local look value |
| `vn_ui::{widgets, icons, fonts, modal, brand}` | all four | 39 icons and 30-odd widgets, drawn and tested once |
| `vn_shell::chrome::{Chrome, View, Screen}` | all four | each application's hand-drawn top bar and rail are gone |
| `vn_platform::{store, paths, instance}` | four | atomic writes, folder policy, one window per data directory |
| `vn_platform::{runner, open}` | personal, ranger | process groups, argv safety, URL/file opening |
| `vn_platform::{autostart, elevation, power, watch}` | ranger | the platform matrix written once |
| `vn_platform::log` + `vn_shell::logs` | launcher, personal | the live view and the file are the same records |
| `vn_core::{job, notice, output, time, window, diff, glob, report, schedule, debounce}` | several | the vocabulary a frame and a job board run on |
| `vn-core::{lines, hex, compare}` | finance, ranger | one reader, one encoding, one comparison |
| `vn-signature::pattern`, `vn-binary` | ranger | the parser door held |
| `vn-net` | launcher only | personal and finance promise no TLS stack; ranger has no network |

The parser door earned itself: ranger deleted its PE/ELF/Mach-O reader and its byte-pattern
engine, and kept only what the shared crates cannot express (§12.4).

### 12.2 What the ports kept, and why

- **Money, NIF, the tax calendar, receipts, rules** — finance, one product.
- **Sigma, quarantine, collectors, packs, tray, journal** — ranger, one product.
- **The `[DOCKER]`/`[MCP]`/`[AI]` tag vocabulary and the `Mcp` line** — personal. A tag is a
  product's own words; the core classifies a line, it does not name the product's tools.
- **`Load<T>` as a request state** (Unknown/Loading/Ready/Failed) — personal. `vn_core::load`
  is a file outcome, a different question with a different answer.
- **The TLS-free network half** — personal (`curl` for GitHub, raw TCP for Ollama) and finance
  (no socket at all). `vn-net` cannot be the suite's only door, and it is not.

### 12.3 The gaps the ports found

| Candidate | Consumers | Verdict | Shape |
| --- | --- | --- | --- |
| **Chrome copy is English** | personal, finance (Portuguese); launcher English; ranger English | **yes** | a `Copy` string struct on `AppMeta` or `View`: theme chip, rail foot, dismiss, title |
| **`vn_ui::modal` close chip** | personal, finance, ranger | **yes**, with the copy | the same struct |
| **`Chrome::set_screen`** | personal, finance, ranger | **yes** | a setter; all three rebuild the chrome because there is none |
| `vn_platform::hash` with MD5/SHA-1 | ranger | not yet | one consumer; a second database reader would earn it |
| `vn_platform::watch` as an event stream | ranger | not yet | the platform watcher is a poll; ranger's is per-path and event-driven |
| `vn_core::debounce` per path | ranger | not yet | one quiet period is the wrong shape for many paths |
| `.ndb` offsets with levels (`EP+n`, `S0+n`) | ranger | not yet | one consumer; the grammar is ClamAV's, not the suite's |
| `vn_binary` Authenticode and import-hash prefix | ranger | not yet | the prefix is a compatibility question: adding it changes values |
| `vn_platform::journal` (hash-chained) | ranger (finance keeps its audit in the vault) | not yet | one consumer |
| `vn_platform::tray` | ranger | not yet | one consumer and a desktop session to verify |

The first three are one change: a copy value for the chrome. They are the only gaps that a
person using a Portuguese application would notice today, and they are the 0.3.1 candidate.

### 12.4 What the wave proved wrong

1. **"The kit's icons are neutral."** They were vn-personal's twenty-five, exactly. The
   launcher needed fourteen more (`search`, `refresh`, `check`, `alert`, `package`, the
   chevrons, `close`, `folder`, `trash`, `plus`, `grid`, `rows`, `dot`); 0.3.0 added them.
2. **"The theme is shared."** It was six free functions reading the context. 0.3.0 made it a
   `Copy` value (`Theme` + `TypeScale` + `Spacing` + `Radii` + `Geometry`) that an application
   can hold and change, and every port uses it.
3. **"There will be one HTTP crate."** Two products promise no TLS stack in `Cargo.lock`.
   Their network halves stay local, and `vn-net` is the launcher's door, not the suite's.
4. **"The chrome fits every product."** It fits the drawing; it does not fit the words. A
   Portuguese application draws an English "light"/"dark" and rail foot today.
5. **"Deletion means zero local code."** It means zero duplicated *implementation*. Adapters
   survive where the product's policy differs — an error type, a folder rule, a hash family,
   a watcher. They are named in each `docs/PORT-NOTES.md` and none of them re-implements a
   module the core owns.

### 12.5 What is still not in the core

`money`, NIF, tax law, sigma, quarantine, collectors, tray, journal, the launcher's catalogue
and the personal assistant's plans: unchanged from §6 and §11.5, and now with the port as the
evidence rather than the survey.

The release-contract items the ports exposed are not modules: finance publishes only a Windows
archive where the launcher and personal also publish a source folder, and ranger's
`THIRD-PARTY-NOTICES.md` had drifted because its generator is not in the tree. Both are
follow-ups in those repositories, not reasons to grow the core.
