# Audio timing and control

**Status (2026-12-15).** A1 delivered, with A2 stable identity, graph-plan install and its
conformance/measurement delivered. The target rail and readback, the absolute event schedule
with the callback cutover, and the public offline render driver are implemented. Control
addresses a stable `NodeKey`; `NodeId` remains the compiled slot and the processor-facing
`Event` address. A prepared `GraphPlan` can replace the running graph at a block boundary, the
adapter owns the bounded replacement/return queues, and the fixed target table resends
surviving targets for the new plan's first block. Node latency and tail are compiled into the
plan, reported per node and for the graph, and published on the output status. The Audio page
is rebuilt with the engine strip, signal-flow lane, ADSR curves and prepared graph; the A2
conformance and measurement are delivered and recorded in
[`AUDIO-CONFORMANCE.md`](AUDIO-CONFORMANCE.md). The A1 exit conditions in §10 are covered by
the tests named in §13 and in that record.

A0 found that a public event is a frame offset inside one block, that the device queue can
reject the newest update, that no parameter state can be read back, and that reset does not
restore parameter targets. A1 turns those into one timing model and one control contract.
It keeps the engine free of devices, files, clocks, threads and locks; concurrency belongs to
the adapter that talks to a control surface.

## 1. Two events and one target

| Concept | Who consumes it | Time | What it means |
| --- | --- | --- | --- |
| **Block event** (`Event`) | A `Processor` in one `Engine::process` call | Offset inside that block | A change the processor applies while rendering the block. It names the compiled `NodeId`; the engine creates it from a scheduled event. |
| **Scheduled event** (`ScheduledEvent`) | The engine's timeline | Absolute frame | A timed change addressed by stable `NodeKey`. The engine retains it until the block that contains its frame. |
| **Parameter target** (`ParameterTarget`) | The engine, from an adapter | No frame; the next block start | The latest desired value from a control surface, addressed by `(NodeKey, ParameterId)`. It is not a timed transition. |

The engine does not expose a block-relative event as its public timeline API. A caller that
wants a future change uses a scheduled event. A caller that wants a control change to take
effect as soon as possible uses a parameter target. "Immediate" therefore has a defined home
and does not rely on frame `0` happening to mean the next callback.

## 2. The timeline

- The engine's render clock is a monotonic frame count. `Engine::process` covers the half-open
  block `[frame_position, frame_position + frames)`.
- A scheduled event names an absolute frame. The engine retains future events and applies an
  event only in the block that contains its frame.
- Callback and file partition boundaries are delivery details. A block boundary does not drop
  a future event and does not redefine its time.
- The engine owns a bounded pending schedule allocated at build. The builder sets its capacity
  with `with_scheduled_event_capacity` (default 1024); the compiled graph's capacity is fixed
  for its lifetime. An event that would exceed it is rejected and counted.
- The engine assigns each accepted scheduled event a monotonic arrival sequence. The order
  within the schedule is `(frame, arrival sequence)`. A caller may hand events in any order;
  the engine inserts them into that order.
- A scheduled event that arrives with a frame before the current block start is **late**. It is
  rejected and counted, never applied at an arbitrary later time. A target change is not a
  scheduled event and is never late.
- At the same frame, events for the same parameter are applied in arrival order. The last
  assignment wins. Duplicates are not silently merged.
- A target command observed at a block start is applied before any scheduled event at the
  first frame of that block. A scheduled event at a later frame in the block can still change
  the same parameter after the target.
- A schedule overflow drops the arriving scheduled event, not a target. It is counted. This is
  the reason a scheduled event is a best-effort transition, while the target rail is the
  guaranteed final setting.

The engine converts due events into block-local `Event`s for the processors. The processor
side keeps the cheap local offset; the public side has one absolute coordinate.

## 3. Final targets and the control rail

The final-state guarantee is a property of the adapter plus the engine, and it must not depend
on the scheduled-event queue:

- The control adapter owns one target slot per declared parameter. A slot carries the latest
  value and a generation that increments on every accepted write, including a rewrite of the
  same value.
- The adapter serialises writers on the control side. The audio callback reads the slots
  without a lock. A burst of writes can be coalesced to the latest value; no accepted write's
  final value may be lost.
- The callback converts changed slots into parameter targets and passes them to the engine for
  the next block. A target never travels through the scheduled-event queue.
- The engine applies every accepted target command it is given at the block start. Reserved
  capacity for the target list is not shared with the scheduled-event capacity, so an event
  flood cannot displace it.
- The adapter keeps the desired target after it is sent. A scheduled event that changes the
  same parameter does not rewrite the desired target. A later control write, even of the same
  value, increments the generation and is delivered again.
- A target write is rejected when its node or parameter is unknown or its value is not finite.
  A finite value outside a descriptor's range is delivered; the range in the descriptor is the
  editor's range, and the processor applies its documented safety clamp. The engine does not
  clamp to the editor range and does not hide the difference between the requested target and
  the processor's safe result.

The engine's public parameter-target path is a list per block, not a thread-shared object. The
control adapter in `vn-audio-io` keeps the atomics and the control-side writer lock. Other
adapters, including a future host adapter, must provide the same guarantee if they claim one.
Offline rendering has no queue to lose a target against; its driver takes targets directly.

This keeps `vn-audio` free of `std::sync`: the engine validates and applies control data but
does not own a second thread's state.

## 4. Reading parameter state

A1 makes the target value of a parameter readable without reading the smoothed DSP state.

- `Processor` gains a `parameter_value(parameter)` readback. A processor that declares a
  parameter and has a target value implements it. The trait's default returns `None`; the
  engine does not invent a default and present it as the node's current target.
- `Engine` exposes the same read by node and parameter. It reads the target the processor will
  use, not the filter's memory, an envelope's current level or a signal's phase.
- The built graph exposes its parameter addresses and descriptors, so a host can enumerate
  `(node, parameter, descriptor)` without relying on insertion order.
- A snapshot is the caller's list of target values. Restoring writes them through the target
  rail. A1 defines no snapshot file format and no serialization of DSP state.
- A readback is an off-audio operation. It takes no lock and allocates nothing; it must not be
  called from the render callback.

Readback answers "what will this parameter move toward?" It does not promise a sample-exact
mirror of a smoother's current value, and no plugin or host state format is implied.

## 5. Reset

A0 asked for a decision. A1 chooses:

- `Engine::reset` clears the frame count, clears the pending scheduled events, and calls each
  processor's `Processor::reset` to clear DSP history. It **does not** change parameter targets.
  It also keeps the cumulative dropped-event and dropped-target counters; they are diagnostics
  of the engine's lifetime, and starting them at zero is a new-engine operation.
- `Processor::reset` is documented as a DSP-history reset, not a preset recall. The A0 finding
  is resolved by making the contract match the behaviour instead of adding a hidden parameter
  restore.
- The adapter keeps its desired targets across an engine reset. A caller that wants the values
  from a previous snapshot writes them through the target rail. A caller that wants a fresh
  initial graph builds a new engine.
- Reset is not a live editing operation. The engine is owned by the render thread, so a live
  adapter coordinates a reset with its own callback and discards or reissues any scheduled
  events it still holds. A reset that clears the engine's pending schedule while an adapter
  keeps future events at the old frame positions would violate this contract.

This is also the rule that makes reset reproducible: two runs from the same parameters and the
same schedule agree. It does not promise a fresh set of parameters.

## 6. The engine block interface

A1 adds two control inputs to one block render:

- the parameter targets to apply at the block start;
- the scheduled events arriving in this call, including events whose frame is in a future
  block.

Both are caller-owned slices. The engine validates them against the final block shape before
rendering, applies targets first, applies due scheduled events at their frames, and leaves the
future part of the schedule for later blocks. A bad node or parameter address, a non-finite
value, a late event and a full schedule are counted refusals; none may poison a node, panic or
make the block partially rendered merely because one event was invalid.

After a target or a scheduled event changes a parameter, the node's own target is updated by
the block event the engine builds. The engine's public readback therefore reports the change
after the block that applied it, not before.

The render path still allocates nothing. The pending schedule and the per-node event scratch
are sized at build; target commands have their own reserved capacity. The engine takes no lock
and makes no blocking call.

The exact Rust shape can be one `BlockControl` value or two slices; that is an implementation
choice. The order and priority are not: targets, then scheduled events, with the frame and
arrival-sequence rules above. The tree now has `Engine::process_with_targets` taking scheduled
events and targets; `Engine::process` is the same call with no targets.

## 7. Offline rendering

The public offline driver is `Engine::render_offline`, a thin user of the same engine and not a
second renderer:

- It starts at the engine's current frame and renders `frames` frames into caller-owned planar
  input and output buffers. The span is processed in blocks of at most
  `min(max_block_frames, frames)`.
- The buffers are validated first: exact channel counts and at least the requested span in every
  channel. Output beyond the span is untouched.
- It takes the initial target commands and the absolute schedule as inputs, applies the targets
  with the first block and submits the schedule once with that block. It uses the same
  scheduling, validation, target priority and processor dispatch as a live block.
- It calls no device, reads no wall clock and spawns no thread. It is not a transport, tempo
  or file layer.
- It does not implicitly reset the engine. A retained future event stays pending after the
  driver returns.
- It allocates its block scratch once before rendering. It is an offline convenience, not a
  callback path; the engine block calls it makes remain allocation-free.
- A zero-frame span validates the buffers and returns without applying targets, submitting
  events or advancing the clock.
- Its result must equal the same graph, targets and schedule rendered manually with any
  compatible block partition.

The driver returns typed `OfflineError` refusals for the buffer shape and for any engine
refusal. It is the public counterpart of the test-side driver A0 added. It lives in the pure
audio crate; file encoding and decoding stay downstream in A4.

## 8. Rules at a glance

| Situation | Rule |
| --- | --- |
| Event frame is inside the current block | Apply it at that frame. |
| Event frame equals the block end | It belongs to the next block. |
| Event frame is in the future on arrival | Retain it within the schedule capacity. |
| Event frame is before the current block start | Late: reject it and count it. |
| Schedule is full | Reject the arriving scheduled event and count it. |
| Two events at the same frame for one parameter | Apply both in arrival order; the last assignment wins. |
| Unknown node or parameter | Reject the event or target; do not apply it. |
| Non-finite value | Reject it; do not let NaN or infinity reach a node. |
| Finite value outside the descriptor range | Deliver it; the processor applies its documented safety clamp. |
| Target and scheduled event at the block's first frame | Apply the target first, then the scheduled event. |
| Several target commands for one parameter in one block | Apply the list in order; the last value wins and one target slot is used. |
| Target write while the scheduled queue is full | Still accepted; the final target is not queue work. |
| Same target value written again | Accepted and delivered again; generation distinguishes it. |
| Scheduled event after a target | May change the effective value; it does not rewrite the adapter's desired target. |
| Zero-frame block | A no-op: apply no target or event, accept no schedule change, and queue nothing. Submit controls with a non-zero block. |
| Reset | Clear DSP history, frame count and pending schedule; keep targets and cumulative drop counters. |
| Queue pressure | Only scheduled events can be dropped; targets cannot. |

## 9. Device boundary

`OutputHandle` has a parameter-target interface beside its scheduled-event queue:

- Immediate controls write targets. They do not construct a block-local `Event` at frame `0`.
- Timed controls use scheduled events with absolute frames. The event queue remains bounded and
  best-effort; its producer and the target table take locks only on the control side.
- The callback reads changed target slots and drains queued scheduled events. It passes both
  to the engine. Because the engine retains future scheduled events, a callback boundary no
  longer means an event with a later frame is discarded.
- The target table and the two input lists are allocated before the stream starts. The callback
  does not allocate them. The target table is built from the engine's parameter addresses.
- An adapter that cannot provide the target table must not claim the final-target guarantee.

A1 does not add capture, recovery, timestamps or measured latency. Those remain A3.

## 10. What the implementation must prove

The delivered A1 tests show these properties, at 44.1, 48 and 96 kHz where the claim is about
rate:

1. the same prepared graph, targets and absolute schedule produce the same samples through a
   direct render, a differently partitioned render and the public offline driver;
2. a schedule that spans callback-sized blocks does not lose an event to the boundary; the
   final target survives a full scheduled queue, including when the queue rejects other events;
3. the ordering table above holds for sorted input, shuffled input, duplicates, unknown
   addresses, non-finite values and late events;
4. target and schedule handling allocate nothing in the engine render path or in the adapter's
   target-table callback work; the crate's callback render function (queue drain, schedule,
   targets and conversion, including a saturated queue over a 2,000-callback run and every
   handled output format) is under the guard, while the cpal host callback remains A3. The
   public offline driver's one-time block scratch is outside the callback path and is not part
   of that guard;
5. target readback and reset semantics match this page, and a snapshot restored through the
   target rail reproduces the target values;
6. the target table passes its own test under writer bursts without an audio-side lock.

The correctness gate gains these tests. Wall-clock measurements stay in the A0 benchmark and
its successors, not in the test assertions.

## 11. Out of scope for A1

- Transport, tempo maps, MIDI, automation lanes or ramps; these are A5.
- Runtime graph replacement, stable node handles or state transfer; these are A2.
- Node latency and compensation; these are A2.
- Capture, device recovery, clock timestamps and measured latency; these are A3.
- File codecs, WAV and resampling; these are A4.
- Plugin metadata and host adapters; these are A5.
- A serialized snapshot format or a preset file.

A ramp, a timed automation curve or a MIDI note has to become scheduled events in a later
phase. A1 defines the frame and the rules those events will obey; it does not add the event
kinds.

## 12. Alternatives not taken

- **Keep events block-relative and let each adapter schedule them.** Each adapter would then
  own a different interpretation of callback boundaries, and an event could be lost at the
  boundary without the engine knowing. The engine owns the timeline instead.
- **Put parameter targets in the event queue.** Queue pressure would then be able to lose the
  final control value. Targets have a separate, lossless path.
- **Put the shared target table in `vn-audio`.** It would put a control-side lock and atomics
  into the pure crate. The engine receives targets per block; the adapter owns the table.
- **Make `reset` restore parameter targets.** A reset would then silently turn knobs and
  discard edits, and a snapshot restore would be ambiguous. Reset clears processing state;
  targets are restored explicitly.
- **Clamp every value to the descriptor range in the engine.** Descriptor ranges are editor
  ranges; processors intentionally keep a wider safety range. The engine delivers finite data
  and the processor remains responsible for staying safe.
- **Make every processor event absolute.** The per-sample offset is the natural unit inside one
  block and keeps processor code simple. The absolute coordinate belongs at the public
  timeline, where it is converted once.

## 13. Implementation order

The tree must stay green after each slice:

1. **Target rail and readback — delivered 2026-12-15.** `ParameterTarget`, `ParameterInfo`,
   `Engine::parameters`, `Engine::process_with_targets`, `Processor::parameter_value`,
   `Engine::parameter_value`, `Engine::dropped_targets`, the `vn-audio-io` target table,
   `OutputHandle::set_parameter` and the reference screen's target writes. Tests cover target
   order, rejection, reserved capacity, readback, duplicate-target resolution, burst
   coalescing, the DSP-only reset for every reference target, snapshot restore and the
   no-allocation target path.
2. **Absolute schedule — delivered 2026-12-15.** `ScheduledEvent`, the engine-owned pending
   schedule (heap-ordered by frame and arrival sequence), `with_scheduled_event_capacity`,
   late/invalid/overflow counting, reset of the pending timeline, and the device callback
   passing future events once. The engine now accepts scheduled events, not block-local
   `Event`s. `tests/schedule.rs` covers future retention, exact frame application, sorting,
   same-frame arrival order, invalid/late events, full capacity, finite out-of-range values and
   reset. The callback tests cover retention, late counting, a full control queue and the
   allocation guard. The reference application's engine tests use the scheduled API.
3. **Offline driver — delivered 2026-12-15.** `Engine::render_offline`, `OfflineError`, the
   planar input/output driver, typed buffer refusals, zero-frame handling and the third A1
   conformance path. `tests/offline.rs` covers current-frame start, future retention across
   driver calls, external-input copies, output beyond the span, buffer errors and zero-frame
   no-ops. The full-chain conformance test compares direct, split and offline output with the
   same targets and schedule at 44.1, 48 and 96 kHz.

Each slice updates [`AUDIO-CONFORMANCE.md`](AUDIO-CONFORMANCE.md) with the check that now
exists, and each retains the A0 evidence that block partition and preparation size do not
change the reference chain.
