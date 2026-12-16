# Audio A2 — graph lifecycle, state and latency

**Status (2026-12-15).** Delivered. The A2.0 decisions are recorded in section 13. Stable
`NodeKey` identity, the `GraphPlan`/`Engine` split, block-boundary install, the cut/fade
transition, cut-time processor retention, the adapter-owned replacement/return queues, the
stable-key target carry, node latency/tail declarations, graph latency compensation, the
click test and the rebuilt Audio page are in the tree, and the A2 conformance/measurement is
in: direct/split/offline install equality at three rates, the compensated-parallel benchmark
row and the 256-install allocation-guarded soak. The contract, decisions and test obligations
below are the commitment; the evidence is recorded in
[`AUDIO-CONFORMANCE.md`](AUDIO-CONFORMANCE.md). This page is the plan, not a second contract.
The next phase, A3 device truth, is in [`AUDIO-A3.md`](AUDIO-A3.md).

**Progress.** Stable identity is delivered; `EngineBuilder::add` takes a `NodeKey`, duplicate
keys return `GraphError::DuplicateNodeKey`, `ParameterInfo`, `Engine::parameter_value`,
`OutputHandle::set_parameter`, `ScheduledEvent` and `ParameterTarget` use the key, and the
compiled `NodeId` remains the wiring and processor-facing address. `GraphPlan` now owns the
nodes, scratch, key map, parameter map and output buffer; `Engine` owns the timeline and can
install a prepared plan at a block boundary, with an optional equal-gain linear fade. A cut
can retain unchanged processors; a fade starts fresh state. The output adapter has bounded
replacement and return queues, installs at the callback boundary, drains retired plans via
`OutputHandle::reclaim_retired`, and keeps a fixed target table keyed by stable `NodeKey`; a
plan registers its new parameters off-thread and surviving targets are sent again at the new
plan's first block. Nodes declare latency and tail; the compiler aligns parallel paths and
output channels with preallocated delay lines and reports the path latency and conservative
tail, per node and for the graph. The callback publishes the installed plan's latency and tail
on `OutputStatus`. The Audio page now shows the engine strip, the signal-flow lane with stable
keys and timing, the ADSR curves, the prepared graph with its transition choice, the output
meter and the diagnostics. The page's prepared filter replacement gives the filter a new stable
key and retains the other eight nodes on a cut; the default fade starts all nine fresh. The A2
conformance/measurement is delivered: `conformance.rs` compares the full chain through direct,
split and offline rendering around an install at 44.1, 48 and 96 kHz with state-retaining cut,
fresh cut and fade transitions; `no_alloc.rs` soaks 256 alternating cut/fade installs under the
allocation guard and reclaims every retired plan; the benchmark has a compensated-parallel row.

A1 gave the engine one clock, a durable target rail and an absolute event schedule. A2 gives a
graph a life beyond one build: identity and state survive an edit, a prepared replacement is
installed at a block boundary without allocating or locking on the audio thread, latency and
tails are declared, and parallel paths can be aligned. The engine stays pure: no device, file,
clock, thread, lock or platform API enters `vn-audio`.

## 1. Where the engine is at the start of A2

- A prepared `Engine` is immutable. Its nodes are insertion-indexed `NodeId`s; `NodeId` is
  stable only for that build.
- `Engine` owns both the compiled graph and the timeline. The timeline, schedule and counters
  would be lost by replacing the whole engine.
- A1's target table is in `vn-audio-io`, keyed by the current engine's addresses. Parameter
  values can be read and restored through the target rail, but nothing maps them across a new
  build.
- There is no node latency, no tail metadata, no path-latency report and no delay compensation.
- The public offline driver uses the same block path and therefore inherits an A2 plan swap at
  block boundaries without a second renderer.

A2 will change public identity and the graph API; the releasing change needs an `Upgrading`
note in the changelog. The A1 clock, target/event priority, schedule ordering, reset rule and
allocation boundary stay in force.

## 2. Required contract

| Property | Rule |
| --- | --- |
| Stable identity | Control addresses a node by a key that is stable across builds, not by its slot in one compiled graph. |
| Preparation | A replacement graph is built, connected, parameterised, sized and latency-compensated off the audio thread. |
| Install | The audio callback installs it only at a block boundary, never mid-block. |
| Real-time safety | The install and the transition allocate nothing, take no lock, drop/deallocate nothing, log nothing, block on no thread and do not panic. |
| Retirement | The old graph leaves the audio thread by an ownership handoff and is destroyed on the control side. |
| Timeline | The render clock, pending schedule, target rail and counters belong to the engine, not the graph. They survive a graph install; events for keys that disappeared are refused and counted. |
| Parameter state | Desired parameter values are addressable by stable key; a graph install does not silently discard the owner's desired target set. |
| Transition | A cut is available at a block boundary. A bounded, prepared fade is available when a discontinuous swap would click. |
| Latency | Nodes declare finite latency; the engine reports graph path latency and aligns parallel paths and output channels with preallocated delay. |
| Tails | Nodes declare whether and how long they keep sounding after their inputs become silent; the engine reports a conservative graph tail. |
| Offline | Direct, split and offline rendering still agree; a plan swap is part of the same conformance surface. |
| Boundaries | No device capture, recovery, transports, MIDI, file codec, resampler or plugin adapter is added by A2. |

## 3. Stable public identity

The proposed public identity is a `NodeKey`: an opaque, owner-supplied value that names the
same logical node in two graphs. `NodeId` remains the current compiled slot and the address in
the processor-facing `Event`; it is not the identity a control surface or a future adapter
should retain.

- The builder requires one unique key per node and the same key may reappear in a later plan.
  A duplicate key is a build error. A key may be absent from a plan; that is a normal removal.
- `ScheduledEvent`, `ParameterTarget`, the parameter map and the target table address
  `(NodeKey, ParameterId)`. `ParameterId` remains node-local. A node that changes its
  parameter layout under the same key is a replacement of that node's contract, not a state
  continuity promise.
- A pending event for a key absent from the installed plan is rejected and counted at the
  install boundary; it is not kept indefinitely for the key to return. An event for a key that
  is in the new plan stays pending with its frame unchanged.
- The adapter's target table keeps the owner's desired values by stable key. Values for keys
  absent from the current plan are stored but not sent; values for surviving keys are applied
  to the new plan at its first block. The engine continues to count a target command that
  arrives for a key the current plan does not have.
- A new key is addressed by defaults/constructor values until the owner writes its first
  target.

This is a breaking change from A1's `NodeId` addressing. The implementation slice records the
mapping rule and the upgrading note before the first public type changes. **Delivered
2026-12-15:** `NodeKey` is a `u64`; `NodeId` remains the compiled slot; the builder requires
unique keys; duplicate keys are a `GraphError::DuplicateNodeKey`; the control path uses keys.
Graph-plan install is still to come.

## 4. Engine and graph plan

**Delivered 2026-12-15.** The split is in the tree. `EngineBuilder::build_plan` returns a
prepared `GraphPlan`; `EngineBuilder::build` wraps the same plan in an engine. `GraphPlan` owns
the nodes, scratch, key map, parameter map and preallocated output buffer. `Engine` owns the
timeline, transition state, current plan and retired handoff. The plan's node event capacity is
still sized for the schedule capacity plus the node's parameter count. The boundary below was
the design; the implementation follows it.

- `Engine` owns the timeline, current count, frame position, schedule capacity, replacement
  transition state and the current graph plan.
- `GraphPlan` owns the compiled nodes, connections, scratch buffers, parameter map, event
  buffers, latency compensation delay lines and tail metadata. It is the unit prepared
  off-thread and installed.
- A live install requires the same sample rate, external input/output channel counts, maximum
  block frames and schedule capacity as the running engine. Those are properties of the
  timeline and the device boundary, not an edit inside a running stream. A different shape is
  stop, rebuild and restart, as it is today.
- The plan's node event capacity is sized for the engine's schedule capacity plus that node's
  parameter count, preserving A1's no-displacement rule.
- The plan carries its own parameter map and compensation buffers. The first block after
  install uses the new map; events and targets are resolved through it.

The current `EngineBuilder` becomes the builder for the plan, or for an initial engine, with
the same connection validation. The exact type names and whether an initial engine is built
from a plan are an API decision for the first slice.

## 5. The handoff and the block-boundary install

**Delivered 2026-12-15.** `OutputHandle::install_plan` registers the plan's parameters in the
fixed target table and publishes it through a bounded `rtrb` queue. The callback installs at
most one plan at the start of a callback, returns retired plans through a second bounded queue,
and the control side frees them with `OutputHandle::reclaim_retired`. A full replacement queue
returns the plan to the publisher; a full return queue makes the callback keep the retired plan
and refuse further installs.

The transport stays at the adapter boundary, matching A1's target table. `vn-audio` exposes the
audio-thread operation and the ownership transfer; `vn-audio-io` (or a future host adapter)
owns the queues that carry bytes between threads.

Proposed protocol:

1. The control side builds a replacement `GraphPlan` and its stable-key parameter mapping with
   no device work and no audio callback.
2. It publishes the plan through a bounded single-producer/single-consumer slot to the audio
   callback. If the slot is occupied, `try_publish` fails and returns the plan; it does not
   block.
3. At the next block boundary the callback checks for a plan. It installs only if the retired
   plan can leave the engine when the transition ends. A plan that cannot be retired yet is
   not consumed; it waits.
4. Install moves the plan into the engine at a block boundary. A cut transfers the old plan out
   immediately; a fade keeps the old plan alive until the fade finishes.
5. The callback takes the retired plan and moves it to a return slot. The control side drains
   that slot and drops the old graph off the audio thread. If the return slot is full the
   engine keeps the retired plan and refuses further installs; it never drops it.
6. The callback never sees a destructor run for a graph, node, plan or scratch buffer. A failed
   publish is reported to the control side as a normal `false`/typed result, not a callback
   error.

A queue is not a substitute for the semantic rules: ownership, the block boundary, the stable
key mapping and the retirement order are the contract. The queue may be `rtrb` in the adapter,
but no SPSC queue is added to `vn-audio` itself.

The install path is covered by `assert_no_alloc` at the engine and by the adapter's callback
path. Queue saturation, a full return slot and a replacement during a fade are explicit cases
in that guard; none may allocate, lock, block or drop on the audio thread.

## 6. Transitions and the click test

A graph install can change the signal discontinuously even when every block boundary is
correct. **Delivered 2026-12-15:** the cut and the equal-gain linear fade are in the engine, the
fade spans blocks by elapsed frames, and the old plan is returned after the window. The click
test compares the step of a mismatched cut with the same replacement under an equal-gain fade;
the fade's steps are bounded by its window. Two transitions were proposed:

- **Cut.** Install at the block boundary. The caller is responsible for arranging continuity
  (for example a muted graph or matching steady signal); a cut makes no click-free claim.
- **Fade.** A preallocated dual render over a fixed number of frames declared with the
  replacement. The engine renders both plans for the fade, mixes them with the declared law,
  and retires the old plan when the window ends. Both plans process the same shared timeline;
  events and targets for a key are delivered to the plans that contain that key. A second
  install waits until the fade ends.

The fade length and law are fixed before the install and their scratch is allocated with the
plan. A fade cannot allocate for its length, cannot extend itself and cannot start a second
fade. The engine reports the installed plan's latency; a latency change is not hidden by the
fade. The no-click exit test uses a known step and the fade path, and reports the measured
maximum step; the cut path is tested as a deliberate, documented discontinuity.

**Recorded decision (2026-12-15).** The default is an equal-gain linear fade, with the length
chosen by the caller in frames; 20 ms is the reference default used by the Audio screen. The
shape is not selectable in A2. A fade and node-DSP retention are mutually exclusive: a fade
keeps both graphs live, so it starts the new processors from their prepared state. The old
processors cannot move into the new plan until the fade has finished. A caller that needs both
continuity and a crossfade needs a later explicit state-copy hook, which A2 does not add.

## 7. State across a replacement

Parameter state and node DSP state are different promises. **Delivered 2026-12-15:** the target
table is fixed-capacity and keyed by stable `NodeKey`, a prepared plan registers its new keys
off-thread, and the reader resends surviving targets at the new plan's first block. A cut may
retain unchanged processors; a fade starts fresh.

- **Parameter state.** The owner's desired values live in the adapter's stable-key target
  table and in caller-owned target snapshots. They are not discarded by a plan install.
  Surviving keys receive their desired targets at the new plan's first block; the engine's
  readback reports the effective value of the new plan. A snapshot restored through the target
  rail after an install must match the pre-install desired set for surviving keys.
- **Node DSP state.** **Recorded decision:** an unchanged node is retained by stable key and
  its `Box<dyn Processor>` moves from the old plan into the new plan at a **cut** install. Its
  history, delay lines and internal state then survive without serialization. A new or
  replaced node starts from its prepared construction state. A key that is retained must still
  have the same channel counts, parameter descriptors, latency and tail; otherwise the install
  is refused and the replacement is returned to the control side. A **fade** cannot retain
  node state: both plans are live for the fade, so the new plan starts fresh and the old plan
  is retired when the window closes.
- **No silent best-effort copy.** A2 does not invent a generic byte-serialized snapshot for
  arbitrary processors and does not call a potentially allocating “save state” routine on the
  audio thread. If retained processors do not cover a real use case, a separate fixed-size,
  bounded state-transfer hook is a later decision, not hidden fallback behaviour.

**Validated direction.** The retained-processor path is the zero-copy `Box<dyn Processor>`
move at a cut; a stateful filter and a node with an internal delay are the retention tests. The
fade path deliberately starts a new state. A state hook that runs off the audio thread remains
outside A2; it would be a separate contract, not a fallback hidden inside the fade.

## 8. Latency and compensation

The processor contract gains a finite, prepared latency declaration and a tail declaration:

- latency is in frames at the engine rate, fixed after `prepare`, and never negative;
- tail is finite frames or explicitly unbounded, fixed after `prepare`;
- both are metadata, not audio-thread work; querying them must allocate nothing.

**Delivered declarations (2026-12-15):**

```text
Processor::latency_frames(&self) -> usize        // default 0
Processor::tail(&self) -> Tail                    // default Tail::Frames(0)
```

`Tail` is `Frames(u64)` or `Unbounded`; both declarations are read after `prepare` and the
graph compile only queries them as metadata. The built-in frequency-dependent filters and the
envelope declare `Unbounded`; generators and memoryless nodes declare zero.

The graph compile computes latency along every path. The rule to validate is:

1. a source's path latency is the sum of its node latencies and the delays already added along
   that path;
2. at a node with several inputs, shorter inputs are delayed to the longest input path so the
   node sees aligned inputs;
3. at the graph outputs, shorter output channels are delayed to the longest output path so a
   multichannel adapter receives one aligned latency;
4. the engine reports the resulting maximum latency as a frame count and, where useful, per
   output channel.

Every compensation delay is a preallocated line in the plan. The compile refuses a compensation
amount that does not fit the plan, rather than allocating on the audio thread. A node whose
inputs intentionally need different offsets must declare that through an explicit contract; it
cannot be inferred from the DAG.

A known-delay test processor with a direct parallel path is the primary test: the direct path is
delayed to the covered path, the aligned difference is null, and the reported latency is the
known value at 44.1, 48 and 96 kHz. A serial chain must report the sum of node latencies. A
multichannel output must report one aligned value. The latency report is metadata the adapter
uses; A2 does not claim a measured device round trip.

**Delivered 2026-12-15.** `GraphPlan` and `Engine` report the compiled path latency, the graph
tail and per-node `NodeInfo` (declared latency/tail, path latency/tail, channel counts). The
compile inserts preallocated `DelayLine`s at shorter node inputs and at shorter output channels,
reports the maximum path latency, refuses a path-latency overflow with
`GraphError::LatencyOverflow`, and resets the delay lines with the plan. The known-delay tests
cover serial, parallel and multichannel alignment. `OutputStatus` reports the installed plan's
latency and tail; the device's measured latency remains A3.

## 9. Tails

A tail is the frames a processor may keep producing after its declared inputs become silent.
The plan uses a conservative value; an unbounded feedback tail is not forced to a false finite
number.

- The engine reports the graph's maximum conservative tail, or `Unbounded` when any path
  contains an unbounded processor.
- Tails do not make the offline driver silently render past its span. The caller chooses the
  span. A later file adapter can use the report to decide whether to ask for more frames.
- A sound source is not a tail-after-input case. Its own declared tail policy and the graph
  aggregate rule need to be consistent; the test plan must include a generator, a decaying
  filter and a deliberate unbounded feedback test processor.

**Recorded decision (2026-12-15).** A source or generator with no input contributes
`Tail::Frames(0)`; it has no input to ring out after. The graph tail is the maximum over output
paths of the **sum** of node tails along that path, and `Tail::Unbounded` propagates. The
report is the downstream ring-out after the caller stops the generation; it does not claim the
source itself will become silent. A generator, a decaying filter and a deliberate unbounded
feedback processor are the tests that pin this meaning.

**Delivered 2026-12-15.** The chain sum, branch maximum, source-zero, unbounded propagation and
an IIR filter's `Unbounded` declaration are tested. `NodeInfo` reports both the node's declared
tail and its compiled path tail; the graph and the callback status report the maximum.

## 10. What the A2 tests must prove

At 44.1, 48 and 96 kHz where the claim depends on the rate:

1. a serial known-delay chain reports the sum; a parallel direct/delayed graph is compensated to
   a null difference and reports the maximum latency;
2. every output channel of a multichannel graph receives the same reported latency;
3. the graph compile refuses unrepresentable compensation with a typed error;
4. a stateful node retained across a plan install has the same history; a new node starts fresh;
   parameter targets for surviving keys are not lost and removed-key events are counted;
5. a replacement under load allocates nothing on the audio side, does not lock, drop or block,
   installs only at a block boundary, and returns the old graph for destruction on the control
   side;
6. a cut has the declared discontinuity; a prepared fade has no unexplained step in the defined
   transition test; a second install waits for the fade to finish;
7. the timeline (frame position, pending schedule, readback and counters) survives an install;
8. a full return slot or a rejected publish leaves the running graph untouched and reports the
   condition;
9. the existing A1 tests stay green unchanged, including direct/split/offline equality, target
   priority, no displacement and the allocation guards;
10. a graph install with a full event schedule never allocates in the engine or in the
    adapter callback.

**Delivered 2026-12-15.** Items 1–4 and 6–9 are covered by the engine and adapter tests named
in [`AUDIO-CONFORMANCE.md`](AUDIO-CONFORMANCE.md). Item 5 and item 10 are covered by the
allocation-guarded install, fade and full-schedule tests plus the 256-install soak; item 8 is
covered by the adapter queue tests. Item 9 is the unchanged A1 suite, still green.

## 11. Implementation order

The tree stays green after each slice, and each slice updates this page, the conformance record
and the changelog where the contract changes.

1. **Identity — delivered 2026-12-15.** Stable `NodeKey`, unique-key validation, the
   key-addressed parameter map and control path are in the tree, with the duplicate-key and
   moved-slot tests. The `Engine`/`GraphPlan` split and the install are in the tree too.
2. **Plan build and cut install — delivered 2026-12-15.** `GraphPlan` is built off-thread and
   installed at a block boundary; the old plan is returned by `Engine::take_retired_plan` and
   the adapter's bounded replacement/return queues drive the callback. Queue saturation, a
   shape-mismatched publish and a control-side reclaim are covered.
3. **State and transition — delivered.** Retained-node transfer on a cut, the equal-gain fade,
   fresh-state fade and stable-key target carry through the fixed adapter table are in the
   tree. The click test compares a mismatched cut with an equal-gain fade and passes.
4. **Latency and tails — delivered 2026-12-15.** Processor declarations, path compile,
   preallocated input/output compensation, the graph and per-node reports, the tail aggregate,
   typed latency overflow, and the retained latency/tail contract checks are in the tree.
5. **A2 conformance and measurement — delivered 2026-12-15.** The callback path is under the
   allocation guard, the known-delay and tail tests are in, and the click test is in. The
   direct/split/offline comparison now includes a plan install (state-retaining cut, fresh cut
   and a 96-frame fade spanning blocks, at 44.1, 48 and 96 kHz); the benchmark has the
   compensated-parallel row; and the allocation-guarded soak runs 256 alternating cut/fade
   installs and reclaims every retired plan. The measurements are recorded in
   [`AUDIO-CONFORMANCE.md`](AUDIO-CONFORMANCE.md).

A2.0 is the design-spike slice: it settles the decisions in this page and records the selected
rules before any public type is changed. Starting with the latency report before the plan split
would force a second rewrite; starting with the status quo's `NodeId` would make the first
install a compatibility problem.

## 12. After A2

A2 is platform-neutral. The next device layer is A3 (capture, full-duplex, device timestamps,
stable identity, recovery, measured latency and the first hardware rows), followed by the file
and rate adapters (A4), musical time (A5; plugin hosting is deferred), and backend quality
(A6). The
Windows/macOS/Linux order, the backend questions and the next concrete work are recorded in
[`AUDIO-PLATFORM.md`](AUDIO-PLATFORM.md). No A2 work may add a platform API or a device
dependency to `vn-audio`.

## 13. A2.0 decisions

| Decision | Recorded direction (2026-12-15) | Why it cannot be assumed |
| --- | --- | --- |
| Node DSP state | Retain unchanged processors by stable key on a **cut**; a **fade** starts fresh processors. The retained contract checks channels, descriptors, latency and tail. | A dual render needs two live states; moving one mutable processor cannot feed both. A generic copy hook is outside A2. |
| Fade law and default | Equal-gain linear fade, caller-chosen length in frames; 20 ms is the reference default. A fade cannot overlap or extend. | A correlated and an uncorrelated swap do not want the same law; the click test must name the law. |
| Tail aggregation | Sources contribute 0; serial tails sum; branches take the maximum; `Unbounded` propagates. The report is downstream ring-out after the caller stops generation. | Tails are a promise to the caller and cannot be guessed from the node list alone. |
| Handoff ownership | Adapter-owned bounded SPSC replacement and return queues; the engine owns plan install and retirement semantics and refuses installs while a fade or an unreturned old plan is outstanding. | `vn-audio` must stay free of control-side queues and locks. |
| Stable key addressing | `NodeKey(u64)` is the stable control identity; `NodeId` remains the compiled slot and the processor-facing `Event` address. `(NodeKey, ParameterId)` is the control address. | A1's public `NodeId` cannot be both the stable identity and the insertion slot. |

A2 is not complete until these decisions are implemented and the test matrix above is
evidenced.

## 14. Proposed Audio screen

**Delivered 2026-12-15.** The page now follows
[`mockups/audio-a2.html`](mockups/audio-a2.html): the engine strip (device, rate, block, reported
latency, maximum tail and graph state), the signal-flow lane with stable keys and per-node
latency and tail badges, the ADSR curves, the prepared-graph card with its diff, retained-state
count, transition choice and apply/discard actions, the output meter and the diagnostics.

The page's prepared change replaces the filter node under a new stable key. On a cut that
retains state the other eight nodes survive; a cut fresh and the default 20 ms fade start all
nine fresh. The mockup shows retained state and a fade together; sections 6 and 13 make those
mutually exclusive, and the page shows the transition choice that resolves it. The displayed
latency and tail are the graph's declarations, not a measured device round trip. An actual
capture of the implemented page is in
[`mockups/audio-a2-actual.png`](mockups/audio-a2-actual.png).
