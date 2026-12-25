# Plan — the node graph and its editor

**Status:** accepted, 2026-12-05. `vn_ui::chart`, `vn_shell::geometry` and `vn-graph` N1 are
in 0.3.3; the node engine, its kinds and the Graph worksheet are in 0.3.4; the versioned file
format, the canvas, the editor's gestures and the Canvas screen are in 0.3.5. The 0.3.3–0.3.5
tags were placed on `dev` before the reset; **0.3.6 is the first tag on `main`'s merge commit**.
N5 is delivered in 0.3.6: the bounded document load, save/load in the demo, copy, paste and
duplicate, and a window-wide undo. 0.4.5 finished the canvas' reading — the frame, the collapsing
inspector, the four paint fixes — without reopening N6, which stays deferred. The maintainer
has admitted the module as a core crate ahead of a second downstream consumer; the exception and
its cost are in §4. This is the working plan for the wave after 0.3.5; the contract is still
[`PLAN.md`](PLAN.md), and [`PLAN.md`](PLAN.md) §9.3 points here.

**The decision is made.** A crate normally enters this repository only when at least two
downstream applications need it. The reference application is not a downstream application.
The maintainer has chosen to admit the node graph now anyway: `vn-graph` goes into `crates/`,
`vn-ui::nodes` into the kit, and the reference application gets the Graph screen before a
downstream application uses it. The demo is the first consumer; downstream adoption is the
second proof, not a precondition. §4 records the exception and what it costs.

**In one paragraph.** The graph is a headless dataflow model: nodes with typed pins, links
from an output to an input, a topological plan, and a bounded evaluation. `vn-graph` is that
model, its kinds, its engine and its file format; `vn-ui::nodes` is the canvas, palette and
inspector; the reference application gets a Graph screen. It is written from the design of
`egui-app-nodes`, not ported: no `unsafe`, no panic, no I/O, typed wires, a deterministic plan
and a bounded evaluation. The milestones are N0–N6: N1 in 0.3.3, N2 in 0.3.4, N3–N5 in
0.3.5 (N5 except save/load), and N6 in 0.3.6–0.3.7.

---

## Part I — the assessment

### 1. The tree today

Measured in this checkout on 2026-12-06:

| Fact | Evidence |
| --- | --- |
| `v0.3.5` is the released version; its tag points at the pre-squash `dev` tip, so `main` has the identical tree but `git describe` still reports `v0.3.2`. | `git describe --tags`, `git log`, `git diff` |
| `dev` is even with `main` after the 0.3.5 reset. | `git rev-list --left-right --count origin/main...origin/dev` |
| The gate is green. | `cargo xtask ci` → `ci: ok in 16.7s` (warm) |
| 689 test results pass with `--workspace`, doctests included, in this checkout; the README badge carries the same count. | the gate's `test result:` lines, summed |
| 12 crates and one reference application. | `crates/`, `apps/` |
| The largest crates are the vocabulary and the machine: `vn-platform` (6 073 lines), `vn-core` (5 800), `vn-ui` (8 212 with the chart and the canvas), `vn-graph` (3 529). | `Get-ChildItem -Recurse -Filter *.rs` |
| The pure crates are held to the layering audit; `vn-shell` is the only `eframe` dependency. | `cargo xtask audit` |

The 0.3.x line closed the seams the four ports found and added the two modules the
assessment named as obvious: the chart and the window geometry. What is left is the node
graph — the last big interface primitive the kit does not have.

### 2. What is obvious to develop

The candidates, with the evidence and the consumer count that decide them:

| Candidate | Evidence | Consumers | Effort | Verdict |
| --- | --- | --- | --- | --- |
| **Node graph and editor** | the request; the kit has no canvas; `egui-app-nodes` is a working design reference | none downstream; the demo is the first, by the exception in §4 | 4–6 weeks | **This wave**, admitted |
| **`vn_ui::chart`** | the earlier assessment: finance, ranger and personal draw charts by hand; the palette and type scale already exist | three | 1–2 weeks | **On `dev`, 0.3.3** |
| **Window geometry** | `WindowPrefs` held only `screen` and `dark`; `launch::native_options` always used the brand's start size | all four | 1–2 days | **On `dev`, 0.3.3** |
| **`vn_platform::tray`** | ranger is the only application with one; `tray-icon` + `ksni` is a platform matrix that needs a real desktop session | one | 1–2 weeks | **Defer**; the consumer rule still says no |
| **`vn_net::update`** | launcher; personal's `LauncherUpdate` is unverified | one | 3–5 days | **Spike, no module** |
| **`vn_platform::journal` / `backup`** | ranger / finance + personal; not asked for by the ports | one / two | 1–2 weeks | **Measure**, do not start |
| **Fuzz targets for the parsers** | declined in 0.3.2; the deterministic mutation harness runs in the gate | — | — | **Closed** |

### 2.1 What can be built in this repository now

| Work | State | Next |
| --- | --- | --- |
| `vn-graph` model | in 0.3.3; ids, graph, pins, links, limits, errors, 30 tests | closed |
| `vn-graph` engine | in 0.3.4; values, params, kinds, plan, evaluation, report, budget, 43 tests | closed |
| Graph worksheet in the reference application | in 0.3.4; add, wire, edit, evaluate | closed |
| The versioned file format | in 0.3.5; `GraphFile`, schema 1, `to_file`/`into_graph`, 20 tests | closed |
| `vn-ui::nodes` canvas | in 0.3.5; transform, layout, hit test, paint, culling, gestures, palette, inspector, outline, undo, 72 tests | closed |
| Graph screen in the reference application | in 0.3.5; the Canvas tab draws, wires, pans, zooms, undoes and evaluates | save/load is the rest of N5 |
| `vn_ui::chart` | on `dev` in 0.3.3, used by Overview | closed |
| `vn_shell::geometry` | on `dev` in 0.3.3, used by launch and Settings | closed |
| `JsonFile::load_bounded(max)` | not built; the demo's save/load needs it | N5 |
| Tray | deferred; one consumer and a desktop session | not in this wave |

The documentation debt this assessment found is closed: the old phase plans are gone,
`PLAN.md` is at 0.3.5, and the README lists all twelve crates.

### 3. Why the node graph, and why now

1. **It is the last big interface primitive the kit does not have.** The kit draws pages,
   tables, cards, modals and a rail; it does not draw a canvas of things that connect to
   other things. The four applications will eventually want one for flows, pipelines and
   plans; `vn-personal` already has plans as a product concept, and the next port will
   confirm whether it wants to edit them as a graph. The module is admitted now, so that
   question is the review of the API rather than a gate in front of it.
2. **The pure half is worth having on its own.** A graph with typed pins, a deterministic
   topological order and a bounded evaluation is a small engine a CLI or a test can use
   with no window. That half is the part `graph-lib` gets mostly right.
3. **The editor half is the demonstration.** The reference application is the place where a
   shared capability is exercised; a Graph screen with a palette, a canvas, an inspector and
   a live evaluation is a better proof than another settings page.
4. **The upstream is a design reference, not a dependency.** `egui-app-nodes` is Rust,
   `unsafe`-free and already splits a headless graph from an egui canvas. It is also built
   against egui 0.33, uses `anyhow`, performs I/O inside the UI crate, and has 44 `unwrap`
   calls, 7 `expect` calls and 4 `panic!` calls. It cannot be dropped in; it can teach the
   shape.

**Why not charts first?** Charts have three certain consumers and are a fraction of the
work. If the goal were the smallest useful module, charts would win. The goal here is the
editor; charts follow it in the next small wave, and they can share the canvas's colour and
layout vocabulary when they do.

**Why not the tray?** One consumer, and a desktop session to verify. It has been the right
answer to defer for several releases; it remains the right answer.

### 4. The two-consumer rule, and the exception

The rule in [`AGENTS.md`](../AGENTS.md) and [`ARCHITECTURE.md`](ARCHITECTURE.md) §8 is not
bureaucracy: it is what keeps a foundation from becoming a framework. It exists to stop a
module entering the core because one product wanted it, and to make every shared crate carry
at least two real users.

**The maintainer has admitted the node graph ahead of that second user.** `vn-graph` goes into
`crates/`, `vn-ui::nodes` into the kit, and the reference application gets the Graph screen
before a downstream application uses it. The decision is deliberate, and this section is the
record of it. Three things make it defensible:

1. **The module is generic.** `vn-graph` names no product concept: a node is a key, a pin, a
   value and a position; the evaluator is a trait the application supplies. The demo's
   `Add` and `Compare` stay in the demo. This is the same shape as `vn-pdf` or `vn-docker`,
   admitted for one consumer because the interface names no domain.
2. **The demo is a real consumer.** It is not a downstream port, but it runs the model, draws
   the canvas, saves the file and catches the layout regressions. A module that only compiles
   is not finished; a module the reference application uses every launch is.
3. **Downstream adoption is the second proof, not the precondition.** The next port that needs
   a graph is the review of this API. If the interface has to be reshaped, that is a normal
   `0.x` change; the alternative — waiting for a product that may not need a graph for a year
   — leaves the capability unbuilt.

**What it costs.** One more crate in the dependency graph of every application; a public API
that a port may want to reshape; and the standing risk that a foundation becomes a framework.
The mitigations are the module boundaries, the non-goals in §15, and the rule that node
semantics never enter `vn-graph`. `vn-ui::nodes` remains a module of the kit, not a second new
crate; an application that does not draw a graph pays its compile time only, and the module
can move to `vn-ui-nodes` later without changing its API.

**N0 is no longer a consumer gate.** It was the day that asked whether `vn-personal` or
`vn-ranger` already had a graph. That question was answered by the maintainer's decision, not
by a survey: the module is admitted now, and the downstream check becomes the first thing the
next port does.

**The maintainer admitted `vn-installer-ui` on 2026-12-25.** This is a deliberate
product-specific exception, not another generic module: the crate owns the VST Craft
Installer's rack layout, theme, controls and dialogs so all visual development has one
upstream owner. `VST_Craft_Installer` is its first consumer. The generic kit is unchanged;
no DAW, plug-in-suite or VST Craft concept enters `vn-ui`, `vn-shell` or `vn-core`.

This exception is narrower than the node graph's. The public surface may name installer
concepts, and its API will be reshaped as the installer's surfaces move, so it is admitted
for ownership rather than for reuse. The mitigations are the view/intent boundary, a purity
audit, no dependency on installer or platform crates, and the rule that a generic mechanism
moves to `vn-ui` only when a second product can use it unchanged. [`INSTALLER-UI.md`](INSTALLER-UI.md)
states the boundary and the cutover record. Version 0.7.0 admitted the crate as a scaffold;
0.8.0 delivered the renderer and the installer cutover. If the boundary cannot hold as the
contract evolves, the crate returns to the installer rather than turning the shared kit into
a framework.

---

## Part II — what `egui-app-nodes` actually is

### 5. The graph lib, in plain words

A node graph is a program written as a picture:

```text
  [ Number 2 ] --out--> [ Multiply ] --out--> [ Add ] --out--> [ Display ]
       ^                     ^                       ^
     a node              a node                   a node                a node
                a link (wire) between two pins
```

- A **node** is a function with a name, some inputs, some outputs and some parameters.
- A **pin** is one argument (input) or one result (output). A pin has a **type** — `Float`,
  `Text`, `Bool`, `Any` — so a wire can be refused before it is drawn.
- A **link** is a wire from an output pin to an input pin. It says "the value produced here
  is the value consumed there".
- A **graph** is a set of nodes and links. A **DAG** is a graph with no directed cycle: no
  path that returns to where it started.
- **Running the graph** means two steps:
  1. **Sort** the nodes so every producer comes before every consumer. This is a
     *topological order*; it exists exactly when the graph is acyclic.
  2. **Evaluate** each node in that order, passing the values on its input wires, storing
     the values it produces on its output wires.

That is the whole idea. The interesting parts are the rules around it: what a wire may
connect to, what happens when a value is missing or has the wrong type, how much work a
graph may do, and what the editor does when a person drags a wire into a cycle.

`graph-lib` (764 lines, 8 tests) is the data model:

| Piece | What it is |
| --- | --- |
| `Graph<N, E>` | nodes (`N` payload), links (`E` payload), typed pins, positions, indexes |
| `NodeId`, `PinId`, `LinkId` | opaque `NonZeroU32` handles, stable for the graph's life |
| `PinType` | `Any`, `Bool`, `Int`, `Float`, `Bang`, `Symbol`, `List` |
| `connect` | validates pin direction, type compatibility, duplicate links, an occupied input |
| `remove_node` | removes the node and every link touching it |
| `compute_topological_order` | Kahn's algorithm; appends any unsorted nodes in id order |
| `dependency_graph_is_acyclic` | whether Kahn's sort covered every node |
| `NodeEvaluator` + `Executor` | a trait and a full-graph pull pass producing `Value`s |
| `Value` | `Bang`, `Bool`, `Int`, `Float`, `Symbol(Arc<str>)`, `List(Vec<Value>)` |

The generics are the part that looks unfriendly. `Graph<N, E>` is only "a graph whose nodes
carry an `N` and whose links carry an `E`". In this plan the payloads are our own `Node` and
`Link`; the `Executor` is a loop over the topological order that calls a trait method per
node. There is no hidden engine and no scheduler: the order is a `Vec<NodeId>`, and the loop
is a `for`.

`egui-nodes` (7 496 lines, 4 tests) is the editor: `NodesEditor` (which owns a headless
`Graph` *and* a second `NodeGraph` and synchronises them), `NodesView`, `NodesWorkspace`
(tabs), the canvas (`scene`, `draw`, `wire`, `pin`, `style`, `transform`), `DefaultNode` /
`DefaultNodeViewer`, and a shell viewer.

### 6. What it gets right

- **The graph is headless.** No egui in `graph-lib`; a CLI can depend on it.
- **Typed pins are in the model, not the drawing.** `connect` refuses a Float-to-Int wire.
- **The editor is a canvas, not a page of widgets.** Pan, zoom, drag, marquee, wire
  dragging, snap-to-grid, collapse, a context menu and a tab strip are all there.
- **The topological order is a first-class function.** It is not buried in a draw loop.
- **The code is `unsafe`-free.** That is the one workspace rule it already meets.

### 7. Why it is not a port

| Upstream fact | The rule here | Consequence |
| --- | --- | --- |
| 44 `unwrap(` and 7 `expect(` calls, 4 `panic!` calls | `unwrap_used`, `expect_used` and `panic` are denied in library code | every one becomes a typed error or a stated default |
| `egui-nodes::io` calls `std::fs` and `anyhow` | `vn-ui` is audited as pure: no filesystem, process, socket or sleeping thread | persistence is the application's job, through `vn_platform::store` |
| egui 0.33 | the suite is pinned to egui 0.37 | every call site compiles again; the canvas, `Frame`, `Sense` and `Ui` APIs all need a pass |
| `NodesEditor` owns a headless graph *and* a view graph, then syncs both | one model is easier to keep correct | the editor borrows the graph; there is nothing to sync |
| `HashMap`/`HashSet` drive wires and indexes | deterministic output; `vn-core` forbids hash maps in the vocabulary | `BTreeMap` and `Vec`; link order is insertion order |
| no node/link/eval limits | a graph from a file is hostile input | `Limits`, `Budget`, typed refusals |
| cycles are allowed, then evaluated in id order | a simple graph should be a DAG | `connect` refuses a cycle and names the nodes |
| `panic!` on `NodeId` exhaustion | a full graph is an error, not a crash | checked allocation |
| 4 editor tests | a canvas is where a regression hides | pure hit-test tests, headless paint tests, interactions in `egui::Context` |
| GPL-3.0 licence | this repository was AGPL-3.0-only when the port was planned | a clean implementation of the design, with the provenance recorded; a verbatim copy would carry its own notice and a licence review |

The upstream is therefore a **reference for the design**, not a source tree to copy. A clean
implementation is smaller: the model and evaluation are about 1 500 lines, the canvas and
its interaction about 1 500, and the tests more than either.

---

## Part III — the plan

### 8. Shape and dependency law

The dependency law gains one edge, and no others:

```text
vn-core  ←  vn-graph  ←  vn-ui
```

`vn-graph` depends on `vn-core`; the canvas will depend on `vn-graph` when
`vn-ui::nodes` lands. Everything else is the law already in
[`ARCHITECTURE.md`](ARCHITECTURE.md) §1: `vn-core ← vn-platform ← vn-shell`,
`vn-core ← vn-ui ← vn-shell`, and the `vn-net` and `vn-sys` branches beside them.

- **`vn-graph`** — the pure crate: identifiers, the graph, typed pins, links and limits are
  in 0.3.3; values, params, kinds, the deterministic plan, the bounded evaluation and the
  report are in 0.3.4, and the versioned file DTO is in 0.3.5 — behind a `file` feature that is
  on by default, with `serde` as its only extra dependency. No egui, no filesystem, no clock, no
  thread, no `panic!`. It depends on `vn-core` for `text` (a label is sanitised with `one_line`
  and cut with `elide`); `serde` is added for the file DTO only, when the DTO lands.
- **`vn-ui::nodes`** — a module of the kit: the canvas, the transform, hit testing, painting,
  selection, wire dragging, the palette and the inspector widgets. It depends on `egui` and
  `vn-graph`, like the rest of the kit depends on `egui`; it does no I/O.
- **`vn-platform`** — unchanged. The application writes `graph.json` with
  `store::JsonFile`, under its own path policy.
- **The reference application** — a Graph screen, a registry of nine node kinds and the one
  evaluator that gives those kinds meaning. Node semantics are the application's policy;
  `vn-graph` ships no `Add` or `Multiply`.

The classes this plan claims, in the vocabulary of [`UPSTREAM-CANDIDATES.md`](UPSTREAM-CANDIDATES.md) §3:

| Part | Class | What bounds it | How it is proved |
| --- | --- | --- | --- |
| `vn-graph` edit | A | `Limits` | a test at ten times each limit |
| `vn-graph` evaluate | A/P | nodes, links, `eval_steps`, value items | a 1 000-node bench and a budget test |
| `vn-ui::nodes` paint | P | visible nodes and a capped galley cache | culling; the scratch and cache capacities are unchanged by a still frame |
| `vn-ui::nodes` interaction | A | one gesture | the action tests |
| persistence | application | the file cap | `load_bounded` and `into_graph` tests |

Class F is not claimed for the canvas: a text galley is laid out once per `(text, font,
colour)` and cached, and a still frame reuses it, but the first frame of a new label allocates.
The claim is bounded work, not a heap-free paint pass.

Why not in `vn-core`: `vn-core` has no dependencies, and a graph file needs a serialisable
DTO. Adding `serde` to the vocabulary to support one subsystem would change the property
that makes `vn-core` testable with nothing. A pure crate one level up is the same shape as
`vn-pdf` and `vn-docker`: a self-contained engine with a small dependency.

Why not a second UI crate: the kit is the drawing crate, and the canvas is drawing. The
module boundary is enough; a crate would be another manifest, another row in the dependency
law and another version to keep in step, for a feature one application uses today.

### 9. The model

**N1, N2 and N3 are delivered.** `crates/vn-graph` implements the ids, the graph, typed pins,
links, limits, errors and 30 tests in 0.3.3; 0.3.4 adds `Value`, `Params`, `NodeSpec`,
`NodeRegistry`, `Plan`, `Evaluator`, `Report`, `Budget`, `evaluate` and 13 more tests; 0.3.5
adds the file DTO behind the `file` feature (`GraphFile`, `NodeFile`, `PinFile`, `ParamFile`,
`LinkFile`, `ValueFile`, `FloatFile`, `FileError`, `to_file`/`into_graph`) and 22 more. The
sketch below is the whole model; the document shape is §9.2.

```rust
// vn-graph
pub struct Graph {
    nodes: Vec<Node>,                       // stable insertion order
    by_id: BTreeMap<NodeId, usize>,         // lookup, and the rebuild after a load
    links: Vec<Link>,                       // stable insertion order
    link_at_input: BTreeMap<PinId, LinkId>, // at most one incoming link
    next_node: u32,
    next_link: u32,
    topology_revision: u64,                 // add, remove, connect, disconnect
    payload_revision: u64,                  // label, layout, param, collapse
}

pub struct Node {
    pub id: NodeId,
    pub kind: Kind,                         // a stable key such as "math.add"
    pub label: String,                      // capped, one line
    pub layout: Layout2d,                   // top-left, graph space
    pub collapsed: bool,
    pub inputs: Vec<Pin>,
    pub outputs: Vec<Pin>,
    pub params: Params,                     // sorted by key; deterministic
}

pub struct Pin {
    pub id: PinId,                          // (node, kind, port) — no global allocator
    pub label: String,
    pub ty: PinType,
    pub default: Option<Value>,             // an unconnected input may have a default
}

pub struct Link {
    pub id: LinkId,
    pub from: PinId,                        // output
    pub to: PinId,                          // input
}
```

The three decisions that matter:

1. **A pin is addressed by its node and port, not by a second id space.**
   `PinId { node: NodeId, kind: PinKind, port: u16 }` makes a pin's node and port a lookup
   on the id itself, removes the pin allocator, and makes a pin that names a different node
   impossible to express. Whether the node still exists is a lookup, and a stale id is an
   error rather than a silently wrong value.
2. **One incoming link per input, any number of outgoing links per output.** This is the
   upstream's rule, and it is the right one for a simple graph: a node that needs two
   values gets two input pins, not an ambiguous "which wire wins" rule. Fan-out is free.
3. **Pins are stored on the node.** The registry describes what a kind *usually* has, but
   the graph is self-describing: an unknown kind still draws and round-trips, and the
   evaluator reports `UnknownKind` instead of the loader refusing the whole file.

`NodeId`, `LinkId` and `PinId` are `Copy + Ord`, so every iteration has a deterministic
order. `Graph::nodes()` and `Graph::links()` return slices; nothing in the paint path copies
the graph.

#### 9.1 Limits and errors

```rust
pub struct Limits {
    pub nodes: usize,        // 4 096
    pub links: usize,        // 16 384
    pub pins_per_node: usize,// 32
    pub label_chars: usize,  // 256
    pub text_chars: usize,   // 4 096
    pub eval_steps: u64,     // 100 000
    pub value_depth: usize,  // 8
    pub value_items: usize,  // 1 024
}
```

Every edit that can grow the graph checks a limit and returns
`GraphError::Limit { what, max }`. `NodeId` allocation is checked; exhausting the `u32`
space is a typed error, never a panic. `set_layout` rejects a non-finite or absurd position;
`set_param` rejects an unknown key, a wrong type and an oversized value. A graph loaded from
a file passes through `GraphFile::into_graph(&limits)`, which validates every id, every
link endpoint, every type, every count and every float before the first frame draws it.

The error type is data a page can show:

```rust
pub enum GraphError {
    UnknownNode(NodeId),
    UnknownPin(PinId),
    UnknownLink(LinkId),
    NotOutput(PinId),
    NotInput(PinId),
    InputOccupied(PinId),
    DuplicateLink { from: PinId, to: PinId },
    TypeMismatch { from: PinType, to: PinType },
    SelfLoop,
    WouldCycle { nodes: Vec<NodeId> },
    Limit { what: LimitKind, max: usize },
    InvalidLayout,
    UnknownKind(Kind),
    UnknownParam(String),
    ValueTooLarge,
}
```

`Display` writes a sentence, never a debug dump. The editor turns the sentence into a notice;
a test asserts the sentence for each variant.

#### 9.2 The graph file

`Graph` does **not** derive `Serialize`; its indexes would have to be rebuilt after every
deserialisation, and a skipped field is a graph that looks loaded but cannot find a node.
The wire format is a DTO:

```rust
#[derive(Serialize, Deserialize)]
pub struct GraphFile {
    pub schema: u32,                 // 1
    pub nodes: Vec<NodeFile>,        // id, kind, label, x, y, collapsed, pins, params
    pub links: Vec<LinkFile>,        // id, from, to
}
```

`Graph::to_file()` and `GraphFile::into_graph(&Limits)` are the intended doors, and 0.3.5
ships them. A schema the build does not know is a typed refusal with the version; a later
schema adds a migration function rather than guessing. Params are a sorted `Vec` of
`{ key, value }` pairs, not a map, so two saves of the same graph are the same bytes. A
duplicate id, a link into a missing pin and a cycle are each a sentence naming the node or the
link.

The shipped shape is slightly smaller than the sketch: `NodeFile` carries `id`, `kind`, `label`,
`x`, `y`, `collapsed`, `params`, `inputs` and `outputs`; `PinFile` carries `label`, `ty` and an
optional `default`; `LinkFile` names each end as `{ node, kind, port }`. A `FloatFile` is the
one addition the sketch did not name: a finite float is a JSON number and a non-finite one is
`"nan"`, `"inf"` or `"-inf"`, so a value a node produced round-trips instead of becoming
serde's `null`.

`serde` is an optional `file` feature, on by default; `cargo xtask ci` builds the crate with
`--no-default-features` so the claim that an application can drop it is compiled rather than
asserted. The DTO serialises `Value` as a tagged scalar and rebuilds `Arc<str>` on load; serde's
`rc` feature is not needed, and the wire shape is the contract rather than a derive that happens
to be stable.

### 10. Evaluation

#### 10.1 Plan and cycle

`Plan::build(&Graph)` runs Kahn's algorithm once per topology revision and returns the order
or `GraphError::Cycle { nodes }` with the nodes that are in it. There is no "append the
leftovers and carry on": a graph that cannot be ordered is a graph that cannot be run, and
saying so is more useful than a value that silently depends on node ids.

The delivered `Plan` stores the order. The outgoing adjacency for a dirty pass is the next
step (N6); it belongs beside the plan when the dirty pass lands.

#### 10.2 Values and types

```rust
pub enum Value {
    Bang,
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(Arc<str>),
    List(Arc<[Value]>),
}
```

`Value::ty()` is the runtime type; `PinType::accepts(input, output)` is the wire rule: exact,
or `Any` on either side, or an `Int` output into a `Float` or `Number` input (a lossless
widening). Nothing else is coerced implicitly; the evaluator may coerce a value it accepts,
and a mismatch is `EvalError::TypeMismatch`, not a panic.

`Value` clones are cheap (`Arc` for text and lists). A text node's output is built once per
evaluation, not once per outgoing link.

#### 10.3 The evaluator

`vn-graph` defines the interface and the loop; the application defines the meaning:

```rust
pub trait Evaluator {
    fn eval(
        &mut self,
        node: &Node,
        inputs: &[Option<Value>],   // parallel to node.inputs; None when unconnected
        env: &Env,                  // now_ms, frame — both passed in, never read from a clock
        out: &mut ValueSink,        // one bounded buffer per node
    ) -> Result<(), EvalError>;
}
```

Input values are resolved once per node from the previous outputs, the input's default, or
`None`. A node that returns an error is recorded and its outputs are absent; its consumers
see `None`, while independent branches continue. The report is the page's data:

```rust
pub struct Report {
    pub values: BTreeMap<PinId, Value>, // every output that was produced
    pub errors: Vec<NodeError>,         // node and its typed error
    pub visited: usize,
    pub steps: u64,
    pub budget_hit: bool,
}
```

The budget is spent per visited node; a node's own output count is the `ValueSink` cap. A
graph that exceeds the budget stops with `budget_hit` rather than freezing the window. The
delivered pass is a full pass; the demo's graphs are small. The dirty pass —
`Plan::dirty(changed)` reusing the previous values — is N6, and it is the difference between
"evaluates" and "evaluates while a person drags a slider".

#### 10.4 What runs where

- `vn-graph` evaluation is pure and bounded. It may run on the UI thread for a small graph,
  and it may run on a `Jobs` thread for a large one because `Graph`, `Plan` and `Value` are
  `Send` (no `Rc`, no `RefCell`, no lock).
- The application decides which. The delivered worksheet evaluates synchronously on its
  Evaluate button; a Live toggle and a "Run as job" demonstration for a generated large graph
  are the later milestones, so the no-blocking claim has a live demonstration and not only an
  audit.
- A node that needs the file system, a process or a socket is **not** an `Evaluator` node in
  this design. It is an application job that produces a value, and the graph consumes the
  result. That keeps "pure" true and keeps the frame out of the machine.

### 11. The editor

#### 11.1 API

```rust
pub struct CanvasState {
    pub transform: Transform,           // pan and zoom, graph space ↔ screen space
    pub selection: BTreeSet<NodeId>,
    pub hovered: Option<Hit>,
    pub drag: Option<Drag>,
    pub scratch: Scratch,               // reused buffers and capped caches
}

pub fn show(
    ui: &mut egui::Ui,
    graph: &mut Graph,
    state: &mut CanvasState,
    registry: &NodeRegistry,
    style: &CanvasStyle,
) -> CanvasResponse;                    // response, events, changed flags
```

The canvas owns no graph. The application owns `Graph`, `Plan`, `Report` and `History`; the
canvas borrows them for the call. That is the single structural change from the upstream,
and it removes a whole class of "the two graphs disagree" bugs.

#### 11.2 Layout and hit test

- A node's rectangle is computed from its header, its visible pins and its parameter lines:
  `height = header + max(inputs, outputs) * pin_pitch + params * line_height + padding`,
  `width = kind.width` from the registry (a fixed width per kind, so text measurement never
  runs in a hit test). A collapsed node is its header.
- A pin's position is on the node's left or right edge, at `header + index * pitch`; a
  collapsed node has no pin positions and every wire ends at the header edge.
- `hit_test(graph, screen_pos, transform, style) -> Hit` checks pins first, then the node
  body, then the wire curves, then the background. It is a pure function; its tests do not
  need an egui context.
- The transform is egui's scale-and-translate type (the upstream's `TSTransform`), clamped
  to 0.25–2.0; a non-finite value is replaced by the identity, never trusted.

#### 11.3 Painting

Paint order: background grid, wires, nodes, selection outlines, the wire being dragged, the
marquee. Every step reads the graph's slices; nothing is collected into a temporary `Vec`
per frame.

- **Culling.** The visible graph-space rectangle is computed once; a node or wire outside it
  is skipped before any text is laid out. The loop over all nodes is O(n) but each iteration
  is a rectangle test; 4 000 nodes is still a small number.
- **Text.** A label goes through `vn_core::text::elide`/`one_line`; a value is written into a
  reused buffer by `Value::write_display`. A galley is laid out once per `(text, font,
  colour)` and kept in a bounded cache in `CanvasState` (1 024 entries, cleared on a theme
  change). A still frame looks the galley up; it does not format or lay out text. A collapsed
  node draws its label and nothing else: a one-line header holding the label and the kind puts
  two strings in one strip, and they overlap on every node narrow enough for it to matter. On an
  expanded node the kind is drawn only when the label leaves room for it.
- **Wires.** A cubic Bézier sampled at a fixed 16 points into a reused buffer; a wire is one
  `Shape::line`. A selected wire is a wider line, not a second geometry.
- **Pins.** A filled circle for a connected pin, a ring for an unconnected one; the colour
  comes from the palette and the pin's type, so a `Float` wire and a `Text` wire are
  distinguishable without a legend.
- **Grid.** A dot or line pattern in `palette.border` at the current zoom; snap step 8 px.
- **Theme.** `CanvasStyle::from_theme(&Theme)` reads `surface`, `card`, `border`, `text`,
  `accent`, `ok`, `warn`, `danger`; no colour is written in the module. The existing contrast
  tests then cover the canvas's own surfaces.

#### 11.4 Interaction

| Gesture | Result |
| --- | --- |
| drag a node | move it; snap at 8 px; one undo command on release |
| drag the background / middle-drag | pan |
| scroll | zoom at the pointer, 0.25–2.0 |
| click a node | select it; `Shift` adds or removes; `Ctrl+A` selects all |
| drag on empty space | marquee selection |
| drag from an output pin | a pending wire; compatible inputs highlight |
| drop on an input pin | `Graph::connect`; a refusal is one sentence in a notice |
| drag from an input pin | disconnect and re-drag the existing wire |
| click a wire | select it; `Delete` removes it |
| `Delete` / `Backspace` | remove the selected nodes and their links, as one command |
| right-click | the palette (empty space) or node/wire menu |
| double-click a node | focus the inspector |
| `F` | frame all nodes; `Esc` cancels the pending wire or the selection |
| `Ctrl+Z` / `Ctrl+Shift+Z` | undo / redo |

Every gesture that mutates the graph returns a `GraphChange` (topology or payload) so the
application knows whether to rebuild the `Plan` and whether to evaluate.

#### 11.5 Palette, inspector, outline

- **Palette.** A searchable, category-grouped list from the registry (`Math`, `Logic`,
  `Value`, `Output`). Clicking an entry, or dragging it onto the canvas, creates a node with
  the registry's pins and defaults at the drop position. The search reuses
  `vn_core::search::Query` and the kit's `search_field`.
- **Inspector.** A side panel, not part of the canvas. It shows the selected node's kind,
  label, parameters (typed widgets), input values from the last `Report`, and the node's
  error if it has one. Editing a parameter marks the graph's payload revision and the
  application evaluates when "Live" is on.
- **Outline.** The accessible path. A focusable list of every node (`kind · label`), with the
  selected row highlighted, Up/Down moving through the list, and `Enter` opening the
  inspector. The canvas itself gets a `WidgetInfo` label ("Node graph, 12 nodes, 14 links; use
  the outline to navigate") and a focus ring; a screen reader can operate the graph through
  the outline without reading a picture. This is the same decision the rail made in 0.3.2:
  the painting is not the only interface.

#### 11.6 Undo and redo

A command log, not a snapshot per edit. `Command::{AddNode, RemoveNodes, Connect, Disconnect,
Move, SetParam, SetLabel, Collapse}` with `apply` and `invert`; a drag produces one `Move` on
release, not one per frame; a parameter edit merges with the previous command for the same
node and key while the field has focus. The history is capped at 100 commands and is not
persisted. `Graph::insert_existing(node, links)` is the door the inverse of a removal needs;
it preserves ids, so redo is exact.

#### 11.7 The frame budget

- The canvas may not clone the graph, collect nodes or format a string per node per frame.
- The proof is capacity, not a counting allocator: a second paint of an unchanged graph adds
  no entry to the galley cache and does not grow the scratch buffers. Implementing a counting
  allocator needs `unsafe`, which the workspace forbids, so this plan does not pretend to it.
- A graph of 200 visible nodes and 400 links is the reference case; the paint pass is
  measured in the benchmark, and the demo's status bar shows the last evaluation time, not
  the paint time (a paint time that changes with the GPU is not a number the model owns).
- The `vn-ui` audit already refuses filesystem, process, socket and sleeping thread; the
  canvas adds no way around it. `vn-graph` joins `PURE_CRATES` in `xtask`.
- No `Instant` in `vn-graph`; the application measures evaluation with `Instant` and prints
  it.

#### 11.8 What 0.3.5 shipped, and the two places it differs

`vn-ui::nodes` is in the kit: `transform`, `layout` (node size, pin positions, the wire sampler,
the hit test), `paint`, `state` (the transform, selection, gesture, galley cache), `interact`
(the gestures and the one entry point), `undo` (the command log), and `panels` (palette,
inspector, outline). It owns no graph, does no I/O and has 72 tests.

Two deliberate differences from the sketch above:

1. **A node's width is computed from character counts, not `kind.width`.** `NodeSpec` has no
   width field, and adding one would have been a contract change for a measurement. The
   property the sketch wanted is kept: the hit test never shapes text.
2. **A wire's point list is one small `Vec` per visible wire per frame.** egui's `Shape::line`
   owns its points, so a reused buffer cannot be handed to the painter. The scratch buffer is
   still reused for the hit test, and the reused part of the paint pass — text — is the
   expensive one: a still frame lays out no text at all. A short label is looked up by `&str`
   and allocates nothing; only a label longer than its box is elided, and that allocates for
   that one label. Nothing in the paint or drag path copies the graph, the selection or the
   gesture: the drag is updated in place.

Three gestures from §11.4 are not built, and are named here rather than implied: the right-click
context menu, dragging a kind from the palette onto the canvas (a click already lands the node
at the centre of the view), and double-click to focus the inspector. The palette, inspector and
outline make every one of them reachable another way; a later release can add the shortcuts
without changing the model. Two details differ from the sketch in the same way: the outline
navigates with `Tab` and `Enter` through egui's own focus rather than a custom `Up`/`Down` list,
and the inspector shows each **output's** last value because the report holds outputs, not a
node's resolved inputs.

#### 11.9 The N5 close-out: the document, the clipboard, the window's undo

The work after 0.3.5 closes N5's editing half:

- **The bounded load.** `JsonFile::load_bounded(max)` checks the file's metadata before parsing,
  so a hand-edited graph cannot turn into an unbounded read. The demo caps `graph.json` at 4 MiB.
- **Save and load in the demo.** The session owns `JsonFile<GraphFile>` at
  `paths.data_file("graph.json")`; load at startup, save with Ctrl+S and a button on either
  editing page. A corrupt or oversized document leaves the seed in place and shows the sentence.
- **Copy, paste and duplicate.** Ctrl+C copies the selected nodes and the wires wholly inside
  the selection, Ctrl+V pastes with an offset, Ctrl+D duplicates without touching the clipboard.
  The copy is a value (kind, label, layout, parameters, collapse state), not ids, so it survives
  an undo. A paste or duplicate is one `Command::Batch`, and one undo removes the whole copy.
- **The window's undo.** A focused text field keeps its own Ctrl+Z; everywhere else the window
  handles Ctrl+Z / Ctrl+Shift+Z against the same graph history, so an edit made on the Graph
  worksheet is undone while the Canvas is elsewhere. The canvas' toolbar and API are unchanged;
  `CanvasState::set_external_undo(true)` tells the canvas the window owns the shortcut.
- **Remaining, deliberately.** Theme, settings and page changes are not undoable; the history is
  session state and is not saved. Save is explicit: there is no autosave and no "recent files".
  The context menu, palette drag and double-click focus above are still absent, as are a
  type-mismatch preview while dragging, keyboard nudging, zoom controls, fit-selection, a
  minimap, auto-layout, link labels, and replacing an occupied input by dropping on it (the
  existing wire must be lifted first). Pins and wires remain pointer-only on the canvas; the
  Graph worksheet's choose-by-name controls and the outline are the keyboard path.

### 12. Persistence

The demo owns a `JsonFile<GraphFile>` at `paths.data_file("graph.json")`:

- **Load** at startup: `Load::Missing` seeds the demo graph; `Loaded` becomes the session's
  graph; `Invalid` seeds the demo graph and shows the warning as a notice. The file is never
  allowed to prevent the window from opening.
- **Save** is explicit (`Ctrl+S` and a button): `Graph::to_file()` then `JsonFile::save`.
  A graph is a document; a hidden write on every drag is not what a person expects.
- **Size.** `JsonFile::load_bounded(max)` in `vn-platform` checks the file's metadata before
  `read_to_string`, with the same `Load` outcomes, because a graph is a document and the
  existing `load` is unbounded. The demo caps the file at 4 MiB; `Limits` caps the parsed
  graph. A 4 MiB file can still hold a large string, but `label_chars`/`text_chars` are
  checked at `into_graph`, and the parse itself allocates no more than the file.
- **Schema.** `schema: 1`. A future schema is a migration function plus a test with a
  checked-in old file; it is never "try to parse and hope".
- **No autosave in v1.** A later release can add a debounced write after an idle second, with
  the same `JsonFile` and a visible "saved" state.

### 13. The demo screen

#### 13.1 The screen

`Demo::Canvas` is the sixth screen, and `Demo::Graph` remains the worksheet that edits the same
session by name:

| Field | Value |
| --- | --- |
| slug | `canvas` |
| label | `Canvas` |
| subtitle | "The same graph, drawn: pan, zoom, wire, undo, evaluate." |
| group | `Runtime` |
| icon | `Icon::Network` |
| badge | none |

The delivered page is a three-column layout — palette (224 points), canvas (the rest),
inspector (252 points) — with a status line under the canvas (`9 nodes · 9 links · 1 selected ·
evaluated in 23 µs · 0 errors`) and a toolbar above it (Evaluate, Live, Frame all, Undo, Redo,
Reset). At **1 020 points or narrower** it stacks: the canvas takes the full width and the three
panels become one chip-selected panel under it, because a canvas squeezed beside two columns
shows nothing. Widths are in egui points, so a 150 % Windows desktop and a Retina Mac reach the
same layout at the same window size.

The page is in the application's log as it is used: `vn_core_demo::graph` carries the seed, the
structural edits and every evaluation with its duration and error count, and
`vn_core_demo::canvas` carries one line per gesture (`move · 9 nodes · 9 links · 1 selected`).
A parameter drag logs at debug, so a slider cannot flood the page. The kit itself stays
log-free: it reports what changed, and the application writes the sentence.

#### 13.2 The seed

A graph that teaches the model in one look:

```text
Two 2 ─┬─ Add ────────────── Sum
       │
Three 3┴─ Compare(lt) ─┐
Five 5 ─────────────────┴─ Select ── Choice
Ten 10 ──────────────────┘
```

The delivered seed is nine nodes: two producers into a sum, a comparison that produces a `Bool`,
fan-out from `Three` and `Five`, and two sinks. Every pin type and both wire directions are on
screen, the arithmetic is checkable by eye (`2 + 3 = 5`, and `3 < 5` selects ten), and each
output prints its value beside the pin.

#### 13.3 The evaluator and the registry

The demo owns `graph.rs`: `NodeRegistry` with nine specs and an `Evaluator` that implements
them. `vn-graph` never learns what addition is. The registry table is Appendix B.

The delivered worksheet has Add, Delete, Reset, two wire pickers, a per-link remove, an
Evaluate button and a report. The Canvas screen adds the Live checkbox, the pointer editing and
the status line's timing. Save/load and the "run as a job" demonstration are the rest of N5.

#### 13.4 Tests

- `vn-graph` today: ids, every `connect` refusal, cycle with its path, remove/insert round-trip,
  limits, deterministic report, evaluation order, a missing input, an independent branch after
  a failure, budget, a node writing too many outputs, a spec default, `Value` display and
  sorted parameters — 43 tests; plus the document round-trip, the wire shape, an unknown
  schema, zero and duplicate ids, a missing pin, a wrong type, a cycle, a budget, a long label,
  one-line labels, a non-finite position, a repeated parameter key, an input default, the
  non-finite float spelling and a hostile document — 63 in the crate.
- `vn-graph` next: the 1 000-node bench (N6).
- `vn-ui::nodes` (delivered, 0.3.5): 72 tests — the transform round-trip and its clamps, node
  size, pin positions, the hit test for node, pin, wire and background, the wire sampler,
  graph bounds, selection rules, the marquee, the move/delete/wire commands, the undo log,
  the parameter merge, the cap, a 3-node headless paint that finds the labels and the
  parameter value, a still frame that lays out no text again, a culled node, the 200-node
  paint, the palette's categories and its search, the inspector's fields, and the outline in
  the accesskit tree.
- The demo page is checked by the gate (it is an application, not a library); the seed
  evaluates to 5 and the page's controls are exercised by hand until the canvas lands.
- `cargo xtask ci` is the gate; the benchmark is not a test.

### 14. Milestones

| # | Milestone | What lands | Estimate | Release |
| --- | --- | --- | --- | --- |
| N0 | **Decide** | the exception in §4: `vn-graph` in `crates/`, `vn-ui::nodes` in the kit, the demo as the first consumer | done | — |
| N1 | **The model** | `vn-graph`: ids, graph, pins, links, limits, errors, tests | delivered in 0.3.3 | 0.3.3 |
| N2 | **The engine** | values, params, kinds, `Plan`, `Evaluator`, `Report`, budget, the worksheet | delivered in 0.3.4 | 0.3.4 |
| N3 | **The canvas, read-only** | the versioned file DTO; `vn-ui::nodes`: transform, layout, hit test, paint, culling, theme, the headless paint test | delivered in 0.3.5 | 0.3.5 |
| N4 | **The editor** | selection, drag, wires, palette, inspector, outline, undo/redo | delivered in 0.3.5 | 0.3.5 |
| N5 | **The demo** | the Canvas screen, the seed, the nine kinds, Live evaluation, save/load through `JsonFile::load_bounded`, copy/paste/duplicate, and the window-wide undo | delivered in 0.3.6 | 0.3.6 |
| N6 | **The proof** | the 1 000-node bench, the dirty pass, accessibility, docs, the gate | deferred (core paused) | — |

The dependencies are N0 → N1 → N2 → N3 → N4 → N5 → N6, except that N5's page shell can start
beside N3 and N4's undo can follow the rest of the editing. N0 is done: the crate goes into
`crates/vn-graph`, the canvas into `vn-ui::nodes`, and the demo is the first consumer.

### 15. Risks and non-goals

**Risks.**

- **Scope.** A node editor is a product. The plan's answer is the non-goals below and a
  release boundary after each milestone; the editor is not allowed to grow a second feature
  set because it is fun.
- **The exception becomes a precedent.** The crate ships before a downstream user. The
  mitigation is that `vn-graph` stays generic, the demo's node semantics stay in the demo,
  and the next port is the API review. If two ports pass without a graph, the crate is
  reconsidered rather than defended.
- **egui 0.37 surprises.** The upstream is 0.33; the migration is mechanical but every call
  site compiles. N3 is the checkpoint: if the canvas API fights the kit, the style and the
  module boundary change, not the model.
- **A canvas is hard to make accessible.** The outline is the answer, and it is a testable
  one; the canvas is not claimed to be readable by a screen reader.
- **Performance claims before a benchmark.** The plan states a budget and a benchmark, not a
  frame rate; N6 is where the number exists.
- **The file format becomes a contract.** `schema` is versioned from the first save, and the
  first save is in N5, not in a later cleanup.
- **GPL provenance.** The upstream is GPL-3.0. This repository was AGPL-3.0-only when the
  port was planned and is now MIT OR Apache-2.0. The
  implementation is written from the design; if a file is ever copied, its notice travels
  and the licence review happens before the merge.

**Non-goals.** No cycles or feedback edges (a later explicit delay node, if ever); no
subgraphs; no tabs (the demo is one graph); no multi-user editing; no plugin loading, no
scripting language, no code generation; no WASM, mobile or a second viewport; no DSP engine,
no game engine, no general-purpose visual programming language. The graph is a simple
dataflow DAG that a window can run and a person can edit.

### 16. Definition of done

1. `cargo xtask ci` is green, including `cargo doc` with warnings denied.
2. `vn-graph` is in `PURE_CRATES`, has no `unsafe`, no `unwrap`/`expect`/`panic` in library
   code, no clock, no thread and no I/O; `vn-ui::nodes` adds no side effect to the kit.
3. The Graph screen is in the demo, seeded, evaluated, saved and loaded, and drawn at the
   minimum window size by `vn-ui-test`.
4. The model and evaluation have tests for every refusal and the bench prints the 1 000-node
   number.
5. `ARCHITECTURE.md` gains the `vn-graph` row and the dependency edge; `MODULES.md` moves the
   row from Next to Implemented; the README's crate table and docs table name it;
   `CHANGELOG.md` has the release's section and the `Upgrading` note (none for downstream,
   because nothing existing changes).
6. The provenance of the design is recorded in `NOTICE`/`THIRD-PARTY-NOTICES` if any code is
   derived; the clean implementation says so in `docs/PLAN-NODES.md` and the crate docs.
7. The two-consumer exception is recorded in `PLAN.md`, §4 of this plan and the 0.3.4
   changelog; the release note says the crate is new and has not been adopted downstream yet.

---

## Appendix A — the upstream map

| Upstream | Here | What changes |
| --- | --- | --- |
| `graph-lib/src/ids.rs` | `vn-graph/src/ids.rs` | `PinId` becomes `(node, kind, port)`; checked allocation |
| `graph-lib/src/model.rs` | `vn-graph/src/model.rs` | one model, `BTreeMap` indexes, limits, cycle refusal, no panic |
| `graph-lib/src/pin_type.rs` | `vn-graph/src/value.rs` | `PinType` + `Value`; `accepts` includes the lossless `Int` → `Float` widening |
| `graph-lib/src/eval.rs` | `vn-graph/src/eval.rs` | `Plan`, `Evaluator`, `Report`, budget, dirty pass; no `Executor`-owns-the-graph |
| `graph-lib/src/error.rs` | `vn-graph/src/error.rs` | one error type for the model and the file; sentences |
| `graph-lib/src/layout.rs` | `vn-graph/src/layout.rs` | as is; finite check |
| `egui-nodes/src/ui/editor` | `vn-ui/src/nodes/` | no second graph, no sync; the canvas borrows |
| `egui-nodes/src/ui/nodes_engine/canvas` | `vn-ui/src/nodes/canvas.rs` + `paint.rs` + `hit.rs` | egui 0.37; theme tokens; culling; scratch buffers |
| `egui-nodes/src/ui/nodes_engine/mod.rs` | `vn-ui/src/nodes/` | no `slab`; node storage is the graph's `Vec` |
| `egui-nodes/src/ui/default_node.rs` | `apps/vn-core-demo/src/graph.rs` | the nine demo kinds and their evaluator |
| `egui-nodes/src/ui/workspace.rs` | later | tabs are a non-goal for 0.3.x |
| `egui-nodes/src/io.rs` | the demo, via `vn_platform::store` | the UI crate does no I/O |
| `egui-nodes/src/ui/editor/shell_viewer.rs` | later | a shell viewer is a second product |

## Appendix B — the demo's node kinds

| Kind | Inputs | Outputs | Parameters | Meaning |
| --- | --- | --- | --- | --- |
| `value.number` | — | `Float` | `value: Float` | a constant |
| `value.text` | — | `Text` | `value: Text` | a constant |
| `math.add` | `Float`, `Float` | `Float` | — | `a + b` |
| `math.subtract` | `Float`, `Float` | `Float` | — | `a - b` |
| `math.multiply` | `Float`, `Float` | `Float` | — | `a * b` |
| `math.divide` | `Float`, `Float` | `Float` | — | `a / b`; zero is an error on the node, not a panic |
| `logic.compare` | `Float`, `Float` | `Bool` | `op: enum` | `a < b`, `a <= b`, `a == b`, … |
| `logic.select` | `Bool`, `Float`, `Float` | `Float` | — | the true or the false branch |
| `output.display` | `Any` | — | — | the sink the status bar reads |

That is enough to show a conditional, a fan-out, two types and an error. A later
`vn-graph::nodes` module can ship the math set when a second application needs the same
semantics, but the names above are the demo's, not the crate's.
