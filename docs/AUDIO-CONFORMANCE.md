# Audio conformance and measurement

**Status (2026-12-14).** A0 record. This page defines the terms the audio tests use, maps the
contract in [`AUDIO.md`](AUDIO.md) to checks that exist, and records the first measurement
baseline. A missing check is named with the phase that owns it; it is not quietly treated as
covered.

The engine itself is unchanged by A0. The additions are a test-side conformance driver, a
dependency-free benchmark, and this record. The device side has its own
[`AUDIO-DEVICE-PROTOCOL.md`](AUDIO-DEVICE-PROTOCOL.md).

## 1. Terms

| Term | Meaning in this project |
| --- | --- |
| **Render clock** | The monotonic count of output frames the engine has rendered. `Engine::frame_position` exposes it. It is the seed of the absolute schedule; the public event currently speaks in block-relative offsets. |
| **Block** | The frames handed to one `Engine::process` call. |
| **Partition** | The ordered sequence of block sizes covering a render. Two partitions can have the same total frames and different boundaries. |
| **Prepared graph** | An `Engine` built for a sample rate and maximum block, with every processor prepared and its scratch buffers allocated. |
| **Global frame** | A frame position counted from the start of a test render. The test schedule uses global frames; the harness rebases each event to the block that receives it. |
| **Test-side driver** | The helper that renders a prepared graph in a chosen partition and rebases the schedule. It calls `Engine::process` directly. It is not a public offline API yet. |
| **Final target** | The parameter value a caller intends the engine to hold after all queued changes. The contract is that queue pressure and block boundaries must not silently lose it. It is not guaranteed today. |
| **Latency** | The delay, in frames, between an input or event and its effect at the output. It is not represented on a node or compiled into a path today. |
| **Tail** | The frames a processor needs after its input becomes silent before its own output becomes silent. It is not represented on a node today. |
| **Drop** | A sample or event not delivered or not rendered. Some event drops are counted; queue-full rejection and a silent output substitution are not all represented as one observation. |
| **Observation window** | The interval a diagnostic describes. The present peak is for the last callback; the clip count is cumulative; the UI samples the peak asynchronously. A value is only meaningful with its window stated. |
| **Reset** | `Engine::reset` rewinds the frame counter and calls `Processor::reset` on every node. It does not currently restore parameter targets changed by events; see §4. |

## 2. The conformance harness

The shared fixture and driver live in [`crates/vn-audio/tests/common/mod.rs`](../crates/vn-audio/tests/common/mod.rs).
The fixture is a two-voice graph with `Signal`, `Envelope`, `ChannelStrip`, `Mixer`, `DcBlocker`
and `Filter`, so it covers every stateful reference node and the smoothing paths. The allocation
test uses the same fixture; the fixture is not a second copy of the graph.

[`tests/conformance.rs`](../crates/vn-audio/tests/conformance.rs) renders an event schedule
through the prepared graph and compares every output sample bit for bit:

- `a_block_partition_does_not_change_the_full_chain` renders the same 8,192 frames through one
  block and through a mixed partition from one frame to 2,951 frames, at 44.1, 48 and 96 kHz.
- `a_preparation_size_does_not_change_the_full_chain` prepares the graph for an 8,192-frame
  maximum and for a 64-frame maximum, then renders both with the same 64-frame partition, at the
  same three rates.
- The schedule changes signal shape and frequency, envelope times and gates, channel gain and
  pan, master gain, DC-blocker bypass, filter type, form, cutoff and Q. Its frames include both
  sides of block boundaries (63, 64, 65 and 127, 128, 129) and the last frame of the render.

The comparisons use two fresh preparations rather than resetting one engine after events,
because reset currently keeps the parameter targets written by those events. That is a real
finding of the harness, not a workaround in the test.

These are correctness checks. No wall-clock threshold runs in the CI gate. The measurement
harness is separate and its numbers are below.

Run them with:

```text
cargo test -p vn-audio
cargo bench -p vn-audio --bench render --offline
```

## 3. Contract check map

This is the A0 answer to "does every contract row have a check or a named gap?". The check may
be an existing unit test, an integration test, an audit, or the record in this page.

| Contract row in [`AUDIO.md`](AUDIO.md) | Existing check | What is not covered yet |
| --- | --- | --- |
| Signal and blocks | `block.rs` unit tests; `graph.rs` shape and external-input tests; conformance at three rates. | Channel layouts remain an adapter decision, as stated in the contract. A zero-frame block is not a conformance case. |
| Graph | `graph.rs` tests for refusals, external input, event overflow and no-event reset; conformance and allocation tests use the full chain. | Topology beyond insertion-order construction; a graph compiler is not the engine's job. |
| Time | `conformance.rs` proves partition and preparation-size invariance of the reference chain. `frame_position` is exercised by the graph tests. | A public absolute sample schedule, future events, event ordering across callbacks and a final-target guarantee. **A1.** |
| Control | `parameters.rs` checks ids, ranges, defaults and page labels; `processing.rs` measures smoothing; `no_alloc.rs` exercises events on the full chain. | A single rule for ordering, duplicate, invalid and out-of-range events; final state under queue pressure; general parameter read/restore. **A1.** |
| Graph lifecycle | No check. | Runtime replacement, stable identity and state transfer. **A2.** |
| Latency | No check. | Node latency and tails, graph path latency, compensation and the adapter value. **A2.** |
| Render path | `no_alloc.rs` covers selected built-in chains with the full fixture. `xtask audit` covers our source boundary. | The device callback and conversion path, queue saturation, a long run and the trusted third-party boundary. **A3** (the callback guard is implemented then; the trust issue is a permanent boundary). |
| Device | `vn-audio-io` unit tests check shape refusal before a device opens; the protocol is recorded. | Capture, recovery, timestamps, stable identity, measured latency and a real hardware row. **A3.** |
| Rate conversion | No check. | The explicit adapter, its quality and its latency. **A4.** |
| Diagnostics | `status.rs` unit test covers finite peaks, clip, frame and error counters. | A named observation window for each value, peak accumulation where a peak hold is claimed, and observation under real devices. **A1/A3.** |
| Evidence | The existing DSP tests, `conformance.rs`, the benchmark and this record. | A performance budget, a hardware matrix and a 24-hour soak. **A3** and later. |
| Extension and licence | `unsafe` and layering audits; MIT crate manifests; this record. | A plugin host; plugin sandboxing stays out of scope. **A5.** |
| Stability | The plan and the `0.x` policy. | A second real audio consumer's API review. |

## 4. Findings from A0

1. **Block and preparation size do not change the reference chain.** The conformance tests pass at
   44.1, 48 and 96 kHz with the full stateful chain and a schedule that crosses block boundaries.
   This is strong evidence for the current built-in processors; it is not a theorem about a
   future processor.
2. **Reset is not a full parameter reset.** `Engine::reset` clears DSP state and the frame
   counter, but `Signal`, `Envelope`, `ChannelStrip`, `Mixer`, `DcBlocker`, `Filter` and `Gain`
   keep target values changed by events. A caller that renders, changes parameters and resets
   does not get the prepared parameter values back. A1 must define whether reset restores the
   prepared parameters or only DSP state, and make the documentation match. The test harness
   currently builds fresh graphs for comparisons.
3. **The public event is still block-relative.** The test driver rebases global frames to the
   current block. That is a test convenience, not the public API: a caller cannot yet enqueue a
   future event, and an event for a later callback is dropped by the device drain. This is the
   first A1 change.
4. **The diagnostics have no portable observation windows.** A peak is the last callback's peak;
   the clip count is cumulative; the page samples the peak asynchronously. That is acceptable for
   a meter and insufficient for a measurement claim. A1/A3 must name the window and provide a
   peak that is not missed between UI frames where such a claim is made.
5. **The measurement baseline is CPU and node-buffer only.** It records host timing and the
   explicit node I/O buffers. Event slots, processor state, allocator metadata and the cost of
   the device callback are not part of it. Those appear when the corresponding path has a
   harness; the numbers below do not pretend to be a complete memory or device measurement.

## 5. Measurement baseline

The benchmark is [`crates/vn-audio/benches/render.rs`](../crates/vn-audio/benches/render.rs). It
uses no harness crate and no third-party dependency. Build it with the workspace's bench profile
and run:

```text
cargo bench -p vn-audio --bench render --offline
```

Each fixture runs 20,000 measured 64-frame blocks after 2,000 warm-up blocks at 48 kHz. The
result is the wall-clock cost per rendered frame; the multiple of real time is computed as
`(1e9 / ns_per_frame) / 48000` for one core. A lower number is faster.

Run on 2026-12-14, three runs, median and range:

| Host | Value |
| --- | --- |
| CPU | AMD Ryzen 7 5800X3D, 8 cores / 16 threads, 3.4 GHz nominal |
| OS | Windows 11 Home, 10.0.26300 |
| Host target | `x86_64-pc-windows-msvc` |
| Toolchain | rustc 1.99.0, cargo 1.99.0 |
| Power plan | Balanced |
| Render | 48 kHz, 64-frame blocks, 20,000 measured blocks after warm-up |
| Device | none; engine called directly |

| Chain | Median | Range | Multiple of real time | Fixed node I/O |
| --- | ---: | ---: | ---: | ---: |
| Sine + gain | 19.95 ns/frame | 19.87–22.40 | 1,044× | 3,072 B |
| Signal + gain | 89.60 ns/frame | 89.46–89.64 | 233× | 3,072 B |
| Full chain, no events | 272.67 ns/frame | 270.60–274.02 | 76× | 17,408 B |
| Full chain, 19 events | 278.63 ns/frame | 277.17–279.72 | 75× | 17,408 B |

The node I/O figure is the sum of every node's input and output channels times the prepared
block times 8 bytes: 6 channels for the two-node chains and 34 for the full chain. It is a
calculated buffer footprint, not a heap measurement; event slots, processor state and allocator
overhead are excluded.

These numbers are a baseline for comparison on this machine and toolchain, not a budget and not
a portability claim. The correctness gate remains allocation and semantics only; a wall-clock
threshold belongs in a separate measurement policy once more builds are recorded.

## 6. Known gap list carried out of A0

The items the plan already assigns, kept in one place so the check map is not read as more than
it is:

- A1: absolute sample schedule, event ordering and invalid-value rules, final-target guarantee,
  parameter state, a public offline render driver, and the reset question in §4. The contract
  for this phase is [`AUDIO-CONTROL.md`](AUDIO-CONTROL.md).
- A2: runtime graph replacement, stable identity, node latency and tails, compensation.
- A3: capture/full duplex, callback timestamps, device recovery, stable identity, measured
  latency, callback allocation guard, hardware rows, a soak.
- A4: bounded file decode/encode and explicit sample-rate conversion.
- A5: MIDI, transport/tempo, automation and the CLAP-first host adapter; VST3 after a licence
  decision.
- A6: exclusive backends, dither, verified priority and jitter.

A0 does not claim those phases. It establishes the tests, definitions and baseline the next
phase has to keep true.
