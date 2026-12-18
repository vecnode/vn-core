# Audio conformance and measurement

This page defines the terms the audio tests use, maps the contract in [`AUDIO.md`](AUDIO.md)
and [`AUDIO-CONTROL.md`](AUDIO-CONTROL.md) to checks that exist, and records the current
measurement baseline. A missing check is named openly; it is not quietly treated as covered.

## 1. Terms

| Term | Meaning in this project |
| --- | --- |
| **Render clock** | The monotonic count of output frames the engine has rendered. `Engine::frame_position` exposes it. Scheduled events use this absolute coordinate; a processor event is block-local. |
| **Block** | The frames handed to one `Engine::process` call. |
| **Partition** | The ordered sequence of block sizes covering a render. Two partitions can have the same total frames and different boundaries. |
| **Prepared graph** | An `Engine` built for a sample rate and maximum block, with every processor prepared and its scratch buffers allocated. |
| **Global frame** | A frame position counted from the start of a test render. The engine schedule uses absolute frames; the processor-level helper converts to a block-local offset only at the processor boundary. |
| **Test-side driver** | The helper that renders a prepared graph in a chosen partition and hands the engine its absolute schedule once. It calls `Engine::process` directly. The public counterpart is `Engine::render_offline`. |
| **Final target** | The parameter value a caller intends the engine to hold after all queued changes. The control adapter gives it a lossless rail; a scheduled event may still override it at its frame by design. |
| **Latency** | The delay, in frames, between an input or event and its effect at the output. A node declares its own latency after preparation; the compiled plan reports the path latency and aligns parallel paths and output channels with preallocated delay lines. The device's measured round trip is separate. |
| **Tail** | The frames a processor needs after its input becomes silent before its own output becomes silent. A node declares a finite or unbounded tail; the plan reports the conservative sum along a path and the maximum over output paths. |
| **Drop** | A sample or event not delivered or not rendered. Engine event rejections and control-queue refusals are counted; a silent output substitution and some callback drops are not all represented as one observation. |
| **Observation window** | The interval a diagnostic describes. The present peak is for the last callback; the clip count is cumulative; the UI samples the peak asynchronously. A value is only meaningful with its window stated. |
| **Reset** | `Engine::reset` rewinds the frame counter, clears the pending schedule, and calls `Processor::reset` on every node. It does not restore parameter targets; parameters are settings, not DSP history. The cumulative drop counters are kept. |

## 2. The conformance harness

The shared fixture and driver live in
[`crates/vn-audio/tests/common/mod.rs`](../crates/vn-audio/tests/common/mod.rs). The fixture is
a two-voice graph with `Signal`, `Envelope`, `ChannelStrip`, `Mixer`, `DcBlocker` and
`Filter`, so it covers every stateful reference node and the smoothing paths. The allocation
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
  sides of block boundaries (63, 64, 65 and 255, 256) and the last frame of the render.

The comparisons use two fresh preparations rather than resetting one engine after events,
because reset is deliberately DSP-only: it keeps the parameter targets written by those events.
[`tests/control.rs`](../crates/vn-audio/tests/control.rs) codifies that rule. The test-side
driver hands the engine its absolute schedule before the first block; future events are
retained by the engine, not rebased by the harness.

[`tests/schedule.rs`](../crates/vn-audio/tests/schedule.rs) covers the timeline rules directly:
future retention, exact sample application, ordering by frame and same-frame arrival including
across calls, block-end boundaries, late and invalid events, the finite out-of-range safety
clamp, full capacity and its reuse, zero capacity, reset discarding pending events while keeping
targets and counters, target priority under a full schedule, and the zero-frame no-op. The
callback tests in [`crates/vn-audio-io/src/output.rs`](../crates/vn-audio-io/src/output.rs) cover
event retention across sub-blocks and callbacks, the bounded drain batch, late-event counting on
the status, queue fullness, target survival under a full queue and the allocation guard for the
callback render function. The device layer's own tests cover input conversion for every handled
format, ring overrun/underrun under the guard, a full-duplex render, partition invariance at
44.1, 48 and 96 kHz, shape refusals before device work, separate input/output timing
observations, typed device selection, cpal error classification, recovery advice, known loopback
delays at three rates, the median/spread report and the capture recording drain.
`examples/loopback.rs` and `examples/soak.rs` are the manual hardware measurement and long-run
harnesses. The optional `alloc-guard` feature wraps the cpal callbacks in the guard.

[`tests/conformance.rs`](../crates/vn-audio/tests/conformance.rs) also renders the same full
chain with the same targets and absolute schedule through one direct block, a mixed partition and
[`Engine::render_offline`](../crates/vn-audio/src/offline.rs) at 44.1, 48 and 96 kHz; every
sample is compared bit for bit. [`tests/offline.rs`](../crates/vn-audio/tests/offline.rs) covers
the driver's current-frame start, future retention across calls, external-input copying, output
beyond the span staying untouched, typed buffer errors and zero-frame no-op.

These are correctness checks. No wall-clock threshold runs in the CI gate. The measurement
harness is separate and its numbers are below.

Run them with:

```text
cargo test -p vn-audio
cargo bench -p vn-audio --bench render --offline
```

## 3. Contract check map

This answers "does every contract row have a check or a named gap?". The check may be an
existing unit test, an integration test, an audit, or the record in this page.

| Contract row in [`AUDIO.md`](AUDIO.md) | Existing check | What is not covered |
| --- | --- | --- |
| Signal and blocks | `block.rs` unit tests; `graph.rs` shape and external-input tests; conformance at three rates; `schedule.rs` checks the zero-frame no-op. | Channel layouts remain an adapter decision. |
| Graph | `graph.rs` tests for refusals, external input, schedule overflow and reset; conformance and allocation tests use the full chain. | Topology beyond insertion-order construction; a graph compiler is not the engine's job. |
| Time | `conformance.rs` proves partition and preparation-size invariance and compares direct, split and offline renders. `schedule.rs` proves future retention, absolute-frame ordering and same-frame arrival; the callback tests cover retention across sub-blocks and callbacks; `offline.rs` covers the public driver. | Transport, tempo and automation are not implemented beyond the control-side conversions. |
| Control | `parameters.rs` checks metadata; `control.rs` checks the sorted map, target ordering, target rejection, duplicate-target resolution, readback, snapshot restore and reset for every reference target; `schedule.rs` checks late, invalid, duplicate and over-capacity rules and target priority under a full schedule; `offline.rs` checks the driver's first-target and buffer rules; `no_alloc.rs` covers targets and scheduled events; the target table has a concurrent-writer test and the callback render path has its own tests. | No serialized snapshot format is promised. |
| Graph lifecycle | `graph.rs` checks unique `NodeKey` refusal and key lookup after a compiled slot moves; `control.rs` checks the key-sorted map; `graph.rs` covers `GraphPlan` install, timeline survival, pending-key rejection, the equal-gain fade, retired-plan return, cut-time processor retention, a latency/tail contract refusal and the fade-versus-cut click test. `no_alloc.rs` guards install and fade, including 256 alternating cut/fade installs with every retired plan reclaimed. `conformance.rs` compares direct, split and offline renders around an install at three rates. `output.rs` and `targets.rs` cover the adapter replacement/return queues, target resend after install and the fixed target table. | None known inside the engine. |
| Latency | `graph.rs` covers known-delay serial, parallel and multichannel alignment, path-latency overflow, tail chain/branch/source/unbounded aggregation, the IIR filter's unbounded declaration, and the retained latency/tail contract. `NodeInfo` and `OutputStatus` expose the compiled value; `output.rs` publishes it from the callback. `latency.rs` covers known loopback delays at three rates, the median/spread report and every refusal; `LatencyReport` keeps the external path, device path and clock relation separate. | A recorded hardware loopback row. |
| Render path | `no_alloc.rs` covers selected built-in chains, targets and scheduled events with the full fixture; the `vn-audio-io` guard covers the callback render function, queue drain, target path, schedule, conversion, saturated queues and every handled format. The optional `alloc-guard` feature wraps the cpal data and error callbacks. `xtask audit` covers the source boundary. | A recorded long device run and the trusted third-party boundary. |
| Device | `vn-audio-io` unit tests check shape, rate and ring refusal before a device opens; tests cover the input ring, both overload paths, partition invariance at three rates, typed selection, structured metadata mapping, classified stream errors, recovery advice, the capture drain and the control-side restart operation. | The recorded hardware rows, real-device unplug/replug/default-change cases, the verified clock relation and the 24-hour soak. |
| Rate conversion | `vn-audio-rate` tests cover the named `Fast`/`Balanced`/`High` profiles, fitted-sine quality at the documented rate pairs, the 1:1 bit-exact bypass, the latency/tail/flush report and typed invalid-rate/channel/buffer refusals. `vn-audio-session` tests cover direct and 44.1→48 kHz file feeding through offline engines and the separation of declared engine/adapter latency from measured device latency. | No automated test opens a real device; no measured hardware latency is claimed. |
| Spectrum analysis | `vn-audio-analysis` tests sine/two-tone/DC calibration, silence floor, streamed-window parity, window sizes, power smoothing, reset, no-allocation `push`, malformed configurations and non-finite input. `vn-audio-io` tests the bounded output tap's whole-frame drops, stereo order, sanitization, shapes and callback copy under the allocation guard. `vn-ui` tests the spectrum chart's axes/bins, caps and no-data state; the demo tests its tabs, L/R selection, window/smoothing display and no-device drawing. | Mid/Side, dual traces, overlap/zero-padding, a window-shape choice and a calibrated hardware claim. |
| Synth core | `vn-audio` tests cover voice allocation (free/same-note/stealing/sustain/mono/legato/polyphony/portamento/velocity track), thirteen LFO waveforms, the oscillator stack and its twelve waveforms and modulation, three envelopes and time inputs, the filter responses and modulation inputs, the 32-row route-aware matrix, the 16-row shared matrix and the legacy 19-row template, the route catalogue and validation, the R2 oscillator/filter/per-voice-LFO targets, the R3 shared LFO/effect/master targets and the R4a amplitude-envelope source with control-level readback and their node tests, five effects, step/arp patterns, MIDI parsing and allocation-free render paths. `tests/voice_activity.rs` checks that an idle voice goes silent after release and wakes for the next note; the built-in chain shares a per-voice atomic activity flag between the voice signal, amplitude envelope and the generators it sleeps. `tests/helm.rs` guards the recorded Helm oscillator, filter, envelope, modulation and effect fixtures; `tests/quality.rs` guards the sine residual, waveform non-harmonic floor and steady DC. | The Helm reference evidence is recorded in [`AUDIO-HELM.md`](AUDIO-HELM.md); per-voice traces are bounded, the formant tuner and RPN/MPE limits are in [`AUDIO-SYNTH.md`](AUDIO-SYNTH.md) §5, and the audio-rate transport remains open. The Helm harness itself stays out-of-tree because Helm is not a dependency. |
| Diagnostics | `status.rs` unit tests cover finite peaks, clip, frame, error, dropped-event, callback-interval (late callback and largest gap), input overrun/underrun and separate input/output timing observations; `output.rs` tests late-event and full-queue counting. | A named observation window for every value under real devices and a peak that is not missed between UI frames where such a claim is made. The late-callback count is an observation of host timing, not a hardware underrun proof. |
| Evidence | The DSP tests, `conformance.rs`, the benchmark and this record. | A performance budget, a hardware matrix and a 24-hour soak. |
| Extension and licence | `unsafe` and layering audits; MIT crate manifests; this record. | A plugin host; plugin sandboxing stays out of scope. |

## 4. Findings that shaped the contract

1. **Block and preparation size do not change the reference chain.** The conformance tests pass
   at 44.1, 48 and 96 kHz with the full stateful chain and a schedule that crosses block
   boundaries. This is strong evidence for the current built-in processors; it is not a theorem
   about a future processor.
2. **Reset is a DSP reset, not a parameter reset.** `Engine::reset` clears DSP state and the
   frame counter while keeping target values changed by events. The target rail restores
   settings explicitly. The conformance harness builds fresh graphs for its default-state
   comparisons.
3. **The public event is absolute.** The engine accepts `ScheduledEvent`s with absolute frames,
   retains future events and orders them by frame and arrival. The device callback submits each
   drained event once; a block or callback boundary does not discard a future event. Only the
   processor-facing `Event` remains block-local, by design.
4. **The diagnostics need named observation windows.** A peak is the last callback's peak; the
   clip count is cumulative; the page samples the peak asynchronously. That is acceptable for a
   meter and insufficient for a measurement claim. A device record must name the window for each
   value it quotes.
5. **The measurement baseline is CPU and node-buffer only.** It records host timing and the
   explicit node I/O buffers. Schedule storage, event slots, processor state, allocator metadata
   and the cost of the device callback are not part of it.

## 5. Measurement baseline

The benchmark is [`crates/vn-audio/benches/render.rs`](../crates/vn-audio/benches/render.rs). It
uses no harness crate and no third-party dependency. Build it with the workspace's bench profile
and run:

```text
cargo bench -p vn-audio --bench render --offline
```

Each fixture runs 20,000 measured 64-frame blocks after 2,000 warm-up blocks at 48 kHz. The
result is the wall-clock cost per rendered frame; the multiple of real time is computed as
`(1e9 / ns_per_frame) / 48000` for one core. A lower number is faster. The full-chain event row
preloads one gain event for each measured block during the warm-up; the schedule insertion is
outside the measured window, and one event becomes due in each measured block. The target row
passes five immediate targets on every block.

Run on 2026-12-15, three runs, median and range:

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
| Sine + gain | 20.51 ns/frame | 20.44–20.54 | 1016× | 3,072 B |
| Signal + gain | 90.52 ns/frame | 89.69–91.55 | 230× | 3,072 B |
| Parallel delay, compensated | 27.60 ns/frame | 27.51–27.61 | 755× | 6,144 B |
| Full chain, no events | 274.77 ns/frame | 274.16–275.91 | 76× | 17,408 B |
| Full chain, 5 targets | 286.19 ns/frame | 284.64–287.40 | 73× | 17,408 B |
| Full chain, 1 scheduled event/block | 280.75 ns/frame | 277.56–281.51 | 74× | 17,408 B |

The run-to-run range is wider than the differences among the three full-chain rows on this
host; the rows are baselines, not a ranking. The node I/O figure is the sum of every node's input
and output channels times the prepared block times 8 bytes: 6 channels for the two-node chains,
12 for the compensated-parallel row and 34 for the full chain. It is a calculated buffer
footprint, not a heap measurement; schedule storage, event slots, processor state, the
compensation delay lines and allocator overhead are excluded.

### Routed synth fixture (added 2026-12-17)

The R3/R4a render path has its own row. It prepares eight routed voices with two shared LFOs,
the per-voice LFO, filter and modulation envelopes, the amplitude-envelope source, the step
sequencer, shared-matrix targets and the effects chain, then plays eight notes. The node I/O
figure is the sum over the prepared plan's `node_infos()`, not a hand count. On the same host
and with rustc 1.100.1 the single measured run was:

| Chain | Measured | Multiple of real time | Fixed node I/O |
| --- | ---: | ---: | ---: |
| Routed synth, 8 voices | 9,197.79 ns/frame | 2× | 419,840 B |

This row is a baseline, not a budget. It makes the cost of the full routed synth visible next
to the six generic chains; the earlier rows were not re-run on this date.

These numbers are a baseline for comparison on this machine and toolchain, not a budget and not
a portability claim. The correctness gate remains allocation and semantics only; a wall-clock
threshold belongs in a separate measurement policy once more builds are recorded.

## 6. Known gaps

- Recorded hardware rows, a verified clock relation and the 24-hour soak are still missing; the
  protocol is in [`AUDIO-DEVICE-PROTOCOL.md`](AUDIO-DEVICE-PROTOCOL.md).
- The audio-rate transport and arpeggiator node are not implemented; the page clocks the
  arpeggiator on the control side.
- A route-set change needs a new prepared plan. R1/R2 targets cover the existing envelope/gain
  targets plus oscillator, filter and per-voice LFO targets; R3 adds the shared matrix, the
  shared performance source and the shared LFO, effect and master gain targets; R4a adds the
  amplitude envelope as a poly source at its control level. The Helm reference evidence for
  that work is recorded in [`AUDIO-HELM.md`](AUDIO-HELM.md). Depth is live.
- Per-voice traces are implemented as a bounded decimated waveform ring plus block-rate
  envelope/LFO history, and the Formant has a per-band tuner and X/Y pad; a per-sample or
  longer per-voice capture is still not implemented. RPN bend range is global, MPE zones are
  session state and a hardware MIDI capture is outside this automated suite.
- Other compressed codecs and a sample corpus remain deferred; the spectrum offers L/R,
  selectable window sizes and smoothing but not a calibrated measurement claim.
- Plugin hosting (VST/AU/LV2/CLAP) is deferred by product decision.
- Exclusive backends, dither, verified priority and jitter remain unmeasured.
