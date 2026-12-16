# Audio conformance and measurement

**Status (2026-12-16).** Current through A2 delivery, A3.1 capture and clock, A3.2 identity and
recovery, the A3.3 measurement core, the A3.4 guard/stress close and the A3.5 capture recording
surface, the optional callback guard and the soak harness; **the recorded hardware rows and
the 24-hour soak remain**. In 0.5.2 the synth-core tests also cover
the H1 Synth graph wiring and the H2 voice-parity slices: two shared LFOs plus one per-voice
LFO, three envelopes with envelope-time targets and graphical editing, seeded noise, sub
octave, two full oscillators with transpose/tune/unison/detune/harmonize, bidirectional cross
modulation, integrated mixer levels, 12/24 dB low/high/band, blended-pass and low/band/high
shelf filters, drive, invertible keytrack, envelope depth and the 44.1/48/96 kHz harmonic
profile. This page
defines the terms the audio tests use, maps the contract in [`AUDIO.md`](AUDIO.md) to checks
that exist, and records the current measurement baseline. A missing check is named with the
phase that owns it; it is not quietly treated as covered.

A0 added a test-side conformance driver, a dependency-free benchmark, and this record. A1
slice 1 adds the target rail, compiled parameter map, readback, the DSP-only reset rule and
their tests; the table's own tests live in [`crates/vn-audio-io/src/targets.rs`](../crates/vn-audio-io/src/targets.rs).
A1 slice 2 replaces the public block-relative event input with an absolute `ScheduledEvent`
timeline retained by the engine, and the device callback submits drained events once instead of
discarding future ones. A1 slice 3 adds `Engine::render_offline`; its tests are in
[`crates/vn-audio/tests/offline.rs`](../crates/vn-audio/tests/offline.rs), and the full-chain
conformance test now compares direct, split and offline renders with the same targets and
schedule. The callback tests remain in
[`crates/vn-audio-io/src/output.rs`](../crates/vn-audio-io/src/output.rs). The device side has its
own [`AUDIO-DEVICE-PROTOCOL.md`](AUDIO-DEVICE-PROTOCOL.md).

A2's first slice replaces the control address with a stable `NodeKey`. The builder requires a
unique key per node, the parameter map is sorted by key, and the compiler refuses a duplicate
key. The graph tests check a duplicate-key refusal and that the same key finds the same logical
node after its compiled slot moves; `NodeId` remains the processor-facing `Event` address.

The graph-plan slice adds `GraphPlan`, the `GraphPlan`/`Engine` split and a block-boundary
install with a cut or an equal-gain fade. `graph.rs` covers timeline survival and the returned
old plan on a cut, removal of a pending event for a key the new plan does not declare, the
equal-gain fade and the retired plan, cut-time processor retention versus a fresh cut, and the
refusal of a changed retained-node contract. `no_alloc.rs` puts the install and the fade under
the allocator guard. The adapter tests cover the fixed stable-key target table, target resend
after a plan install, a callback-installed plan and return of the old plan on the next callback,
a full replacement queue, a shape-mismatched plan returned to control, and the allocation guard
around the callback install/return path. The click test, the node latency/tail declarations, the
known-delay compensation tests, the tail aggregation tests, the typed path-latency overflow and
the callback's reported latency/tail are in the tree. The Audio page tests cover the engine
strip, signal-flow lane, ADSR curves, prepared graph, transition labels and apply/discard
controls; the app also tests the graph summary, the filter-node replacement and the transition
mapping.

The A2 conformance close adds the install to the same conformance surface:
`a_plan_install_matches_direct_split_and_offline_rendering` renders the full chain through one
direct block, the mixed partition and the public offline driver around an install at frame
2,169 - a call boundary that is not aligned to the offline driver's 64-frame blocks - at 44.1,
48 and 96 kHz. It runs the install as a state-retaining cut, a fresh cut and a 96-frame fade
that spans blocks in the split and offline drivers; the schedule is retained across the install
and surviving targets are sent again at the new plan's first block. Every output sample is
compared bit for bit. `repeated_cut_and_fade_installs_allocate_nothing_and_return_every_plan`
runs 256 alternating cut/fade installs of the full chain under the allocator guard, processes a
block after each, and returns every retired plan to a pre-reserved control-side vector without
allocating in the callback. The benchmark now has a compensated-parallel row: one generator
split into a direct and a 32-frame declared-latency path, whose shorter path receives the
compiler's alignment lines. The A2 test matrix in [`AUDIO-A2.md`](AUDIO-A2.md) §10 is covered.

## 1. Terms

| Term | Meaning in this project |
| --- | --- |
| **Render clock** | The monotonic count of output frames the engine has rendered. `Engine::frame_position` exposes it. Scheduled events use this absolute coordinate; a processor event is block-local. |
| **Block** | The frames handed to one `Engine::process` call. |
| **Partition** | The ordered sequence of block sizes covering a render. Two partitions can have the same total frames and different boundaries. |
| **Prepared graph** | An `Engine` built for a sample rate and maximum block, with every processor prepared and its scratch buffers allocated. |
| **Global frame** | A frame position counted from the start of a test render. The engine schedule uses absolute frames; the processor-level helper converts to a block-local offset only at the processor boundary. |
| **Test-side driver** | The helper that renders a prepared graph in a chosen partition and hands the engine its absolute schedule once. It calls `Engine::process` directly. The public counterpart is `Engine::render_offline`. |
| **Final target** | The parameter value a caller intends the engine to hold after all queued changes. A1 slice 1 gives it a lossless rail in the control adapter; a scheduled event may still override it at its frame by design. The engine schedule itself is now in place. |
| **Latency** | The delay, in frames, between an input or event and its effect at the output. A node declares its own latency after preparation; the compiled plan reports the path latency and aligns parallel paths and output channels with preallocated delay lines. The device's measured round trip is separate. |
| **Tail** | The frames a processor needs after its input becomes silent before its own output becomes silent. A node declares a finite or unbounded tail; the plan reports the conservative sum along a path and the maximum over output paths. |
| **Drop** | A sample or event not delivered or not rendered. Engine event rejections and control-queue refusals are counted; a silent output substitution and some callback drops are not all represented as one observation. |
| **Observation window** | The interval a diagnostic describes. The present peak is for the last callback; the clip count is cumulative; the UI samples the peak asynchronously. A value is only meaningful with its window stated. |
| **Reset** | `Engine::reset` rewinds the frame counter, clears the pending schedule, and calls `Processor::reset` on every node. A1 settles that it does not restore parameter targets; parameters are settings, not DSP history. The cumulative drop counters are kept. |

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
  sides of block boundaries (63, 64, 65 and 255, 256) and the last frame of the render.

The comparisons use two fresh preparations rather than resetting one engine after events,
because reset is now deliberately DSP-only: it keeps the parameter targets written by those
events. A1 settled that rule, and [`tests/control.rs`](../crates/vn-audio/tests/control.rs)
codifies it. The test-side driver hands the engine its absolute schedule before the first
block; future events are retained by the engine, not rebased by the harness.

[`tests/schedule.rs`](../crates/vn-audio/tests/schedule.rs) covers the timeline rules directly:
future retention, exact sample application, ordering by frame and same-frame arrival including
across calls, block-end boundaries, late and invalid events, the finite out-of-range safety
clamp, full capacity and its reuse, zero capacity, reset discarding pending events while keeping
targets and counters, target priority under a full schedule, and the zero-frame no-op. The
callback tests in [`crates/vn-audio-io/src/output.rs`](../crates/vn-audio-io/src/output.rs) cover
event retention across sub-blocks and callbacks, the bounded drain batch, late-event counting on
the status, queue fullness, target survival under a full queue and the allocation guard for the
callback render function. The A3.4 slice adds a saturated 256-event queue over a 2,000-callback
run and the conversion path for every handled output format, all under the allocation guard.
The A3.1 slice adds [`crates/vn-audio-io/src/duplex.rs`](../crates/vn-audio-io/src/duplex.rs):
input conversion for every handled format and ring overrun/underrun tests under the guard, a
full-duplex render over the input ring, partition invariance at 44.1, 48 and 96 kHz, shape
refusals before device work, and separate input/output timing observations on `OutputStatus`.
A3.2 adds the device-surface tests in
[`crates/vn-audio-io/src/device.rs`](../crates/vn-audio-io/src/device.rs),
[`error.rs`](../crates/vn-audio-io/src/error.rs) and
[`status.rs`](../crates/vn-audio-io/src/status.rs): identity-first default matching with a
visible name fallback, the typed device-selection and cpal kind/interface mapping, classification
of every cpal error kind, and the recovery advice for each class. A3.3 adds
[`latency.rs`](../crates/vn-audio-io/src/latency.rs): known loopback delays at 44.1, 48 and
96 kHz, the median/spread report, the separate external/device path and every refusal of an
invalid measurement. The A3.4 close adds the saturated input-ring overrun/drain and a
2,000-callback full-duplex run under the allocation guard. The A3.5 capture surface has tests
for the interleaved recording drain, pending count and the shape/ring refusals before device
work; `examples/loopback.rs` is the manual hardware measurement path and is compiled by the
gate. The optional `alloc-guard` feature wraps the cpal callbacks in the guard, and a
3-second guarded real output smoke passed with 302 callbacks; `examples/soak.rs` is the
long-run harness and is compiled by the gate.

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

| Contract row in [`AUDIO.md`](AUDIO.md) | Existing check | What is not covered yet |
| --- | --- | --- |
| Signal and blocks | `block.rs` unit tests; `graph.rs` shape and external-input tests; conformance at three rates; `schedule.rs` checks the zero-frame no-op. | Channel layouts remain an adapter decision, as stated in the contract. |
| Graph | `graph.rs` tests for refusals, external input, schedule overflow and reset; conformance and allocation tests use the full chain. | Topology beyond insertion-order construction; a graph compiler is not the engine's job. |
| Time | `conformance.rs` proves partition and preparation-size invariance and compares direct, split and offline renders with the same targets and schedule. `schedule.rs` proves future retention, absolute-frame ordering and same-frame arrival order; the callback tests cover retention across sub-blocks and callbacks; `offline.rs` covers the public driver. | Transport, tempo and automation are **A5**. |
| Control | `parameters.rs` checks metadata; `control.rs` checks the sorted map, target ordering, target rejection, duplicate-target resolution, readback, snapshot restore and reset for every reference target; `schedule.rs` checks late, invalid, duplicate and over-capacity rules and target priority under a full schedule; `offline.rs` checks the driver's first-target and buffer rules; `no_alloc.rs` covers targets and scheduled events; the target table has a concurrent-writer test and the callback render path has its own tests. | No serialized snapshot format is promised; automation/transport are **A5**. |
| Graph lifecycle | `graph.rs` checks unique `NodeKey` refusal and key lookup after a compiled slot moves; `control.rs` checks the key-sorted map; `graph.rs` also covers `GraphPlan` install, timeline survival, pending-key rejection, the equal-gain fade, retired-plan return, cut-time processor retention, a latency/tail contract refusal and the fade-versus-cut click test. `no_alloc.rs` guards install and fade, including 256 alternating cut/fade installs with every retired plan reclaimed. `conformance.rs` compares direct, split and offline renders around an install at three rates. `output.rs` and `targets.rs` cover the adapter replacement/return queues, target resend after install and the fixed target table. The Audio page tests cover the engine strip, signal flow, ADSR curves, prepared graph and transition labels; the app tests the summary and replacement plan. | None known inside A2; the device callback and recovery are **A3**. |
| Latency | `graph.rs` covers known-delay serial, parallel and multichannel alignment, path-latency overflow, tail chain/branch/source/unbounded aggregation, the IIR filter's unbounded declaration, and the retained latency/tail contract. `NodeInfo` and `OutputStatus` expose the compiled value; `output.rs` publishes it from the callback. `latency.rs` covers known loopback delays at three rates, the median/spread report and every refusal; `LatencyReport` keeps the external path, device path and clock relation separate. | The hardware loopback capture and its recorded row. **A3.5**; contract in [`AUDIO-A3.md`](AUDIO-A3.md). |
| Render path | `no_alloc.rs` covers selected built-in chains, targets and scheduled events with the full fixture; the `vn-audio-io` guard covers the callback render function, queue drain, target path, schedule, conversion, a saturated event queue over a 2,000-callback run, every handled output format, every handled input format, the input ring overrun/underrun paths, the saturated input ring and the 2,000-callback full-duplex render. The optional `alloc-guard` feature wraps the cpal data and error callbacks; a 3-second guarded real output smoke on Windows WASAPI shared passed with 302 callbacks and no allocation abort; `examples/soak.rs` is the long-run harness. `xtask audit` covers our source boundary. | The real input callback, a long device run and the trusted third-party boundary. **A3.5** (the trust issue is a permanent boundary). |
| Device | `vn-audio-io` unit tests check shape, rate and ring refusal before a device opens; the A3.1 tests cover the input ring, both overload paths, partition invariance at three rates and separate per-stream timing observations; the A3.2 tests cover typed selection, identity-first default matching with a name fallback, structured metadata mapping, every classified stream error and the recovery advice; the A3.5 capture tests cover the interleaved recording drain and its refusals; `restart` is the control-side stop/open operation; the protocol is recorded. | The recorded hardware rows, the real-device unplug/replug/default-change cases, the verified clock relation and the 24-hour soak. **A3.5**; contract in [`AUDIO-A3.md`](AUDIO-A3.md). |
| Rate conversion | `vn-audio-rate` tests cover the named `Fast`/`Balanced`/`High` profiles, fitted-sine quality at 48→96 kHz and the high profile at 44.1↔48, 48↔96 and 44.1↔96 kHz, the 1:1 bit-exact bypass, the latency/tail/flush report and typed invalid-rate/channel/buffer refusals. `xtask` treats the crate as pure. `vn-audio-session` tests cover direct and 44.1→48 kHz file feeding through offline engines and the separation of declared engine/adapter latency from measured device latency. | The device session opens the real device path in code but no automated test opens a real device; no measured hardware latency is claimed. **A4.** |
| Spectrum analysis | `vn-audio-analysis` tests sine/two-tone/DC calibration, silence floor, streamed-window parity, window sizes, power smoothing, reset, no-allocation `push`, malformed configurations and non-finite input. `vn-audio-io` tests the bounded output tap's whole-frame drops, stereo order, sanitization, shapes and callback copy under the allocation guard. `vn-ui` tests the spectrum chart's axes/bins, caps and no-data state; the demo tests both Audio tabs, L/R selection, window/smoothing display and no-device drawing. | L/R selection, 512–4096-frame Hann windows and 0/50/75/90% smoothing are implemented; Mid/Side, dual traces, overlap/zero-padding, a window-shape choice and a calibrated hardware claim remain open. **A4 extension.** |
| Synth core | `vn-audio` `poly` tests cover free-voice selection, same-note retrigger, released/held stealing, sustain deferral/release, mono/legato, all-off, reset, velocity/note clamps, equal-temperament note mapping, portamento, the live polyphony limit, portamento type gating and the velocity-track curve; `modulation` tests also cover the mod-wheel and raw pitch-wheel channels and the per-voice random retrigger; `tempo` covers the twelve synced divisions, dotted/triplet modifiers, free step timing and the synced period. `lfo` covers thirteen waveforms, rate, depth, phase, waveform changes, sample-and-hold seed determinism, reset and bad events; `osc` covers twelve waveforms (including the step and pyramid families), the sub-shuffle warp, noise, sub octave, both unison banks, harmonize, per-oscillator transpose/tune/level, bidirectional cross modulation, unison normalisation, detune/spread stereo separation, feedback amount/transpose/tune, saturation, sync, portamento, reset, bounded output and the measured harmonic profile at 44.1/48/96 kHz. `envelope` covers delay, hold and curve; `filter` covers the 24 dB answers, drive, keytrack and response; `modulation` covers the bounded matrix, 19 live signed row-depth descriptors, row sums/inversion/clamping, `VoiceSignal` (including mod wheel, raw pitch wheel and random), and the modulated filter/gain/pan/oscillator targets; `meter` covers signed per-voice readback and malformed slots; `effects` covers each of the five nodes, bypass, tails, impulse timing and vowel morphs. `pattern` covers the step values, smoothing, tempo, reset trigger, widened timing ranges and arpeggiator orders/octaves; `midi` covers running status, velocity-zero note-off, pressure, controllers, 14-bit pitch bend and SysEx/realtime skipping; `voice` covers stable keys, a 16-voice render, no cross-voice state leak, default filter/velocity amplitude, each shared LFO, the filter envelope, retrigger/sustain event order, the nineteen-row template with live readback including the amplitude envelope and the new expression sources, the step-sequencer key/row, pitch-bend clamping, the effects keys and the install-retirement path. The `no_alloc` test runs the LFO, allocator, 15-voice oscillator stack, a complete per-voice modulated graph and a full effects-plus-readback-plus-step-sequencer graph under the allocation guard. | Live matrix source/target editing, mono note-priority details, MPE timbre/zones, a hardware MIDI capture and per-voice waveform/LFO views remain; plugin hosting is deferred. **A7.1, A7.2, A7.3, A7.6, the A7.4/A7.5 oscillator, sub, mixer, envelope, filter, A7.7 effects/pattern/application-patch slices and the A7.8 MIDI/MPE, OS input and pitch-bend path are delivered; the selected-voice envelope trace is delivered.** |
| Diagnostics | `status.rs` unit tests cover finite peaks, clip, frame, error, dropped-event, input overrun/underrun and separate input/output timing observations; `output.rs` tests late-event and full-queue counting. | A named observation window for every value under real devices and a peak that is not missed between UI frames where such a claim is made. **A3.** |
| Evidence | The existing DSP tests, `conformance.rs` including the plan-install comparison, the benchmark including the compensated-parallel row, the repeated-install soak and this record. | A performance budget, a hardware matrix and a 24-hour soak. **A3** and later. |
| Extension and licence | `unsafe` and layering audits; MIT crate manifests; this record. | A plugin host; plugin sandboxing stays out of scope. **A5.** |
| Stability | The plan and the `0.x` policy. | A second real audio consumer's API review. |

## 4. Findings that shaped the contract

1. **Block and preparation size do not change the reference chain.** The conformance tests pass at
   44.1, 48 and 96 kHz with the full stateful chain and a schedule that crosses block boundaries.
   This is strong evidence for the current built-in processors; it is not a theorem about a
   future processor.
2. **Reset is a DSP reset, not a parameter reset.** `Engine::reset` clears DSP state and the
   frame counter while keeping target values changed by events. `Signal`, `Envelope`,
   `ChannelStrip`, `Mixer`, `DcBlocker`, `Filter` and `Gain` keep their targets, and the target
   rail restores settings explicitly. The conformance harness builds fresh graphs for its
   default-state comparisons.
3. **The public event is absolute.** The engine accepts `ScheduledEvent`s with absolute frames,
   retains future events and orders them by frame and arrival. The device callback submits each
   drained event once; a block or callback boundary does not discard a future event. Only the
   processor-facing `Event` remains block-local, by design.
4. **The diagnostics need named observation windows.** A peak is the last callback's peak; the
   clip count is cumulative; the page samples the peak asynchronously. That is acceptable for a
   meter and insufficient for a measurement claim. A3 must name the window for each value and
   provide a peak that is not missed between UI frames where such a claim is made.
5. **The measurement baseline is CPU and node-buffer only.** It records host timing and the
   explicit node I/O buffers. Schedule storage, event slots, processor state, allocator metadata
   and the cost of the device callback are not part of it. Those appear when the corresponding
   path has a harness; the numbers below do not pretend to be a complete memory or device
   measurement.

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
host; the rows are baselines, not a ranking. The A0 baseline's "19 events" row used the
block-relative event API, which A1 replaced; it remains in git history and is not directly
comparable to the preloaded scheduled row above.

The compensated-parallel row is one sine generator split into a direct path and a 32-frame
declared-latency path summed by a mixer. The compiler inserts a 32-frame alignment line on the
direct path, so the row measures the compensation buffers on the render path. It is not a
device measurement and not a claim about a faster or slower graph.

The node I/O figure is the sum of every node's input and output channels times the prepared
block times 8 bytes: 6 channels for the two-node chains, 12 for the compensated-parallel row
and 34 for the full chain. It is a calculated buffer footprint, not a heap measurement;
schedule storage, event slots, processor state, the compensation delay lines and allocator
overhead are excluded.

These numbers are a baseline for comparison on this machine and toolchain, not a budget and not
a portability claim. The correctness gate remains allocation and semantics only; a wall-clock
threshold belongs in a separate measurement policy once more builds are recorded.

## 6. Known gap list

The items the plan already assigns, kept in one place so the check map is not read as more than
it is:

- A2: delivered 2026-12-15. Runtime graph replacement, stable identity, node latency and tails,
  compensation, the direct/split/offline install comparison, the 256-install allocation-guarded
  soak and the compensated-parallel benchmark row are recorded above and in
  [`AUDIO-A2.md`](AUDIO-A2.md).
- A3: in progress. A3.1 capture and clock, A3.2 identity and recovery, the A3.3 measurement
  core, the A3.4 guard/stress close and the A3.5 capture recording surface are delivered; the
  recorded hardware rows and 24-hour soak remain. The contract, decisions and slice plan are in
  [`AUDIO-A3.md`](AUDIO-A3.md).
- A4: bounded file decode/encode and explicit sample-rate conversion. A4.1–A4.4 are delivered
  in 0.4.9 in `vn-audio-file` and `vn-audio-rate`; the in-crate safe-Rust WAV codec covers PCM
  8/16/24/32 and IEEE float 32/64. In 0.5.0, the optional `flac` feature adds FLAC and
  `vn-audio-session` adds file+rate+device composition with separate declared/measured latency.
  The development line also adds the three-tab Audio page (Synth, Signal & mixer, Analysis),
  `vn-audio-analysis`, a bounded `vn-audio-io` output tap and `vn-ui::chart::SpectrumChart`;
  the engine still has no FFT.
  The delivered slices, evidence, limits and remaining work are in
  [`AUDIO-A4.md`](AUDIO-A4.md). Other compressed codecs and a sample corpus remain deferred;
  the device session has no automated hardware test, and the spectrum offers L/R, selectable
  window sizes and smoothing but not a calibrated measurement claim.
- A5: MIDI, transport/tempo and automation; plugin hosting (VST/AU/LV2/CLAP) is deferred on
  request.
- A6: exclusive backends, dither, verified priority and jitter.

A0–A2 are complete and A3 is in progress; no device row is claimed yet. They establish the
tests, definitions and baseline the next phase has to keep true.
