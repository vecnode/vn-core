# Audio

**Status (2026-12-15).** A0–A2 are delivered and A3 is in progress. The 0.4.6 release introduced
the audio foundation, 0.4.7 delivered A1, 0.4.8 delivered A2 with the platform-neutral A3
slices, and 0.4.9 delivers A4. The tree has ADSR voices, a mixer, a DC blocker, a filter, more signal sources and
parameter descriptors; the lossless target rail, readback, the absolute scheduled-event
timeline and the public offline render driver; stable `NodeKey` identity, the
`GraphPlan`/`Engine` split, block-boundary install with cut or equal-gain fade, cut-time
processor retention, adapter-owned replacement/return queues, stable-key target carry, node
latency and tail metadata, compiled path alignment and compensation, and the rebuilt Audio
page. **A3 remains in progress on hardware evidence; A4 is delivered in 0.4.9** — capture and
full duplex, callback timestamps, device recovery, stable identity, measured latency and the
first hardware rows remain the open device work. The delivered
A3 slices guard the complete callback stress path (a saturated event queue, a 2,000-callback
run and every handled output format), deliver A3.1 capture and clock (`Duplex` pairs an input
and output stream on one device over a bounded ring, with overrun/underrun counters and
separate per-stream timestamp observations), deliver A3.2 identity, default change and
recovery (typed device selection by stable identity, structured metadata, classified stream
errors and the control-side `restart` procedure), deliver the A3.3 measurement core (a
correlation round-trip report that keeps the recorded external path, the device path and the
spread separate), close the A3.4 guard with the saturated input ring and the long full-duplex
callback run, and deliver the A3.5 capture-only recording surface (`Capture`, `input_devices`,
the loopback example, the optional `alloc-guard` feature and the `soak` harness). A 3-second
guarded real output smoke passed with 302 callbacks and no allocation abort. **The recorded
hardware rows and the 24-hour soak remain. A4 file and rate adapters are delivered in 0.4.9;
A5 musical time remains next; the MIDI parser and the reference application's OS MIDI input
adapter are delivered, and plugin hosting is deferred on request. 0.5.0 adds optional
FLAC, `vn-audio-session`, the two-tab Audio page, a bounded control-side spectrum adapter
(`vn-audio-analysis`) and the first A7 synthesizer-core primitives (voice allocation with
sustain/mono/legato/portamento, an LFO node, the first oscillator stack, a bounded modulation
matrix and a voice builder/atlas) are added.** On the development line after 0.5.1 the Audio
page has a third Helm-shaped Synth tab over a 32-voice plan with a live 1–32 polyphony limit
(default 16), with the playable keyboard and
allocator, two shared mono LFOs plus one per-voice LFO, amplitude, filter and modulation
envelopes with delay/hold/curve and draggable ADSR editing, envelope-time targets, a filter
with 12/24 dB low/high/band, blended-pass and low/band/high shelf responses, drive, invertible
keytrack and envelope depth, oscillator/sub/noise levels, per-oscillator
transpose/tune/unison/harmonize, bidirectional cross modulation, the sixteen-row matrix with
aftertouch and live source readback, feedback with transpose/tune, the five-node master
effects chain, a tempo-synced step sequencer, a held-note arpeggiator, a local versioned patch
bank, a control-side MIDI/MPE parser and pitch-bend path, and a selected-voice envelope trace
over the lock-free readback. The Oscillators, Sub, Mixer, Filter, Envelopes, LFOs, Modulation,
Feedback, Effects, Time/pattern, Presets, Input and Analysis comparison rows are recorded as
done in [`AUDIO-HELM.md`](AUDIO-HELM.md). This
page is the contract for
the audio crates, the record of what has been measured, and the plan for what comes next. The
reference application's Audio screen is a consumer and a test of the engine, not the engine's
design target. The A7 synthesizer-core plan is in [`AUDIO-SYNTH.md`](AUDIO-SYNTH.md).

**Contract map.** The standing timing and control contract is in
[`AUDIO-CONTROL.md`](AUDIO-CONTROL.md); the graph lifecycle and latency contract is in
[`AUDIO-A2.md`](AUDIO-A2.md); the device-truth contract, decisions and slices are in
[`AUDIO-A3.md`](AUDIO-A3.md); the A4 delivery record and remaining composition work are in
[`AUDIO-A4.md`](AUDIO-A4.md); the synthesizer-core plan and Helm comparison are in
[`AUDIO-SYNTH.md`](AUDIO-SYNTH.md); the platform order and cpal audit are in
[`AUDIO-PLATFORM.md`](AUDIO-PLATFORM.md); the device procedure is in
[`AUDIO-DEVICE-PROTOCOL.md`](AUDIO-DEVICE-PROTOCOL.md); and the checks, gaps and measurement
baseline are in [`AUDIO-CONFORMANCE.md`](AUDIO-CONFORMANCE.md). The sections below state the
standing contract, assessment, evidence gates and ordered phase plan.

The design decision behind everything here:

> The engine is the product; a device API, a file format and a plugin format are adapters
> around it.

## 1. Scope and the standard

`vn-audio` is the signal engine. It takes planar sample blocks and control events and returns
sample blocks. It does not open devices, read files, read a clock, spawn threads, log or know
a plugin format. "Pure" describes that boundary, not a lack of state: filters, envelopes and
oscillators carry history, and that history is the signal. "Real-time" describes the render
path: no allocator, lock, blocking call, log, file or socket, no panic, and work bounded for the
block it is given. Those promises apply to our code and to the built-in processors. The
operating system, the driver and the device are measured, not promised. Every source file we
write stays unsafe-free; cpal's FFI remains behind its safe API.

`vn-audio-io` is the one device adapter. File formats, sample-rate conversion, MIDI transport,
plugin formats and the reference screen are layers around it. An in-process `Processor` is
trusted code held to the same contract; the engine is not a sandbox.

The engine is judged by its sample-level result, not its node count. The standard this plan is
written to:

1. signal and time semantics hold at every block size and callback partition;
2. a control change has a defined result, and its final state cannot be silently lost;
3. a graph can be replaced or a device lost without stopping, allocating in, or corrupting
   audio;
4. every quality claim has a test, a measurement or a named-hardware record behind it.

## 2. What is present

### 2.1 Crates and licence

| Crate | Licence | What it owns |
| --- | --- | --- |
| [`vn-audio`](../crates/vn-audio/src/lib.rs) | **MIT** | Planar blocks, the `Processor` contract, the compiled graph, absolute scheduled parameter events with a retained timeline, block-local processor events, a deterministic public offline driver, a lossless parameter-target command path, compiled parameter metadata and readback, the reference nodes `Signal`, `Envelope`, `ChannelStrip`, `Mixer`, `DcBlocker`, `Filter`, `Gain`, `Sine`, `Lfo`, `OscStack`, `ModulationMatrix`/`VoiceSignal`, and the A7 voice allocator/builder/atlas. No I/O, threads, clocks, files, sockets or `unsafe`. |
| [`vn-audio-io`](../crates/vn-audio-io/src/lib.rs) | **MIT** | cpal output, full-duplex and capture-only streams, typed device selection with stable identity and structured metadata, input/output device listing, classified stream errors and control-side restart, sample-format conversion, a lock-free queue of scheduled events with a control-side producer mutex, the per-parameter target table that keeps the final control value out of that queue, left/right global peaks, clip, error, input overrun/underrun and dropped-event counters, the capture recording ring, a bounded engine-output tap (`Output::start_with_tap` / `OutputTapHandle`) for control-side analysis, and the `Output`/`Duplex`/`Capture` and handle splits. |
| [`vn-audio-file`](../crates/vn-audio-file/src/lib.rs) | **MIT** | Bounded in-crate RIFF/WAVE PCM 8/16/24/32 and IEEE float 32/64, optional FLAC integer-PCM behind `flac-codec`, file and live SPSC adapters, the shared decoder/encoder traits, and the offline playback/recording engine sessions. |
| [`vn-audio-rate`](../crates/vn-audio-rate/src/lib.rs) | **MIT** | Explicit `rubato` streaming resampling with named `Fast`/`Balanced`/`High` profiles, a 1:1 bit-exact bypass, bounded caller-owned blocks and a `RateReport` for latency, tail and flush. |
| [`vn-audio-session`](../crates/vn-audio-session/src/lib.rs) | **MIT** | Control-side file → optional rate adapter → engine → device composition and `SessionLatency`; no file, codec or FFT work in the device callback. |
| [`vn-audio-analysis`](../crates/vn-audio-analysis/src/lib.rs) | **MIT** | Fixed-window control-side spectrum analysis over `rustfft`: periodic Hann window, preallocated plan/scratch, dBFS bins, no allocation in `push`, no I/O and no engine dependency. |
| [`apps/vn-core-demo`](../apps/vn-core-demo) | AGPL-3.0-only | The Audio screen and its worker: the Signal & mixer tab keeps the two `Signal → Envelope → ChannelStrip` test voices into a `Mixer`, `DcBlocker` and `Filter`; the Synth tab drives a 16-voice `VoiceBuilder` plan with the keyboard/allocator, shared LFOs, matrix, envelopes, oscillator stack and per-voice filter; Analysis keeps the spectrum. The page owns the engine strip, signal-flow lane, prepared-graph card, device controls, scope and live meter. |

The audio crates are the recorded licence exception to the workspace's AGPL-3.0-only rule:
they carry no application policy and are meant to be reused in other audio software. The
reference application and the rest of the foundation remain AGPL-3.0-only, so a standalone
binary that links the reference application is still AGPL as a whole. Future audio crates are
expected to follow the same MIT rule; a dependency with a copyleft licence needs its own
decision rather than becoming an accidental one.

### 2.2 Engine

The engine is built around one rule: **build off the audio thread, render on it without
allocating**.

- `InputBlock` and `OutputBlock` are planar `f64` views over caller-owned buffers. A processor
  declares fixed channel counts, prepares once, resets off the audio thread, renders one block,
  and may expose parameter descriptors plus prepared latency and tail metadata. The compiled
  graph reads that metadata after `prepare` and aligns parallel paths and output channels.
- `EngineBuilder` adds each processor under a stable [`NodeKey`](../crates/vn-audio/src/event.rs)
  and returns the compiled `NodeId` that wires this build. It connects each input to one
  external channel or one earlier node's output, preallocates node I/O and calls
  `Processor::prepare`. It also collects every node's descriptors into the engine's sorted
  `(NodeKey, ParameterId)` map. The graph is a DAG compiled by insertion order: one source per
  input, fan-out from an output, no hidden reordering. Feedback belongs inside a processor,
  where its delay is explicit. There is no in-place structural editing after build; a prepared
  replacement `GraphPlan` can instead be installed at a block boundary. The compile inserts
  preallocated alignment delays for declared node latency and reports the compiled path.
- `GraphPlan` owns the compiled nodes, scratch, key map, parameter map and output buffer.
  `Engine` owns the plan plus the timeline, transition and counters. `Engine::install_plan`
  transfers a prepared plan at a block boundary: a cut can retain unchanged processors by
  stable key, a fade renders both plans for a caller-chosen window with an equal-gain linear
  mix and starts the new processors fresh. The old plan is returned with
  `Engine::take_retired_plan`; a second install waits for a fade or an unreturned old plan.
- `Engine::process` validates block shape before any node runs. It accepts absolute
  `ScheduledEvent`s into a retained schedule ordered by `(frame, arrival sequence)`, converts
  the due events to node-local `Event`s, copies each connection into the target's scratch
  input through its alignment delay, calls `Processor::process`, and copies the selected source
  to the graph output through its output alignment delay.
  Events due in the block are applied at their frame; future events stay pending. A late,
  unknown, non-finite or over-capacity event is rejected and counted. The schedule capacity is
  set at build (`with_scheduled_event_capacity`, default 1024), and every node reserves enough
  event slots for the whole schedule plus one per parameter, so a scheduled event and a target
  cannot displace each other.
- `ScheduledEvent` names a stable node key, a parameter, an absolute frame and a value. It is
  the public timeline input. `Event::Parameter` is the block-local form the engine delivers to
  a processor; its `NodeId` is the compiled slot, its `frame` is a zero-based offset inside the
  block, and the engine delivers a node's events in non-decreasing frame order. The reference
  nodes smooth their targets.
- `ParameterTarget` is the immediate control input, addressed by `(NodeKey, ParameterId)`.
  `Engine::process_with_targets` applies accepted targets at the block's first frame, before
  scheduled events there. Unknown addresses and non-finite values are rejected and counted; a
  finite value outside an editor range is delivered for the processor's safety clamp. Target
  slots are reserved, so schedule pressure cannot displace them. The non-target
  `Engine::process` is the same call with no targets.
- Parameter descriptors carry id, name, unit, range, default, control kind, scale, precision,
  formatting and choice labels. `Engine::parameters` exposes the sorted stable-key descriptor
  map. `Processor::parameter_value` and `Engine::parameter_value` read the current target, not
  the smoother's instantaneous state. `Engine::reset` clears DSP history, the pending schedule
  and the frame count but keeps the target values and cumulative drop counters; reset is not a
  preset recall.
- The reference processors are the current coverage, not a statement of completeness. `Signal`
  covers a sine, band-limited triangle, square and sawtooth, deterministic white, pink and
  brown noise, DC, a one-sample impulse and a repeating 20 Hz–20 kHz logarithmic sweep.
  `Envelope` is a linear ADSR; `ChannelStrip` is a smoothed dB gain and balance; `Mixer`,
  `DcBlocker` and `Filter` complete the reference chain. The filter has low-pass, high-pass,
  band-pass and notch responses, one-pole and biquad forms, a logarithmic cutoff and a Q. The
  smaller `Gain` node declares a `0..2` editor range but safety-clamps a finite delivered value
  to `0..16` (about +24 dB), so an out-of-range automation value cannot produce infinity.
- The value graph is not the audio graph. `vn-graph` remains the authoring model and its
  `Value` evaluator. `vn-audio` does not depend on it; a future bridge would compile an
  authored graph into a prepared audio plan, not evaluate values per sample.

### 2.3 Device path

The first device slice uses **cpal's baseline host**: WASAPI (shared mode) on Windows,
CoreAudio on macOS and ALSA on Linux. The engine is built for the exact rate the stream
requests; a device that does not expose that rate is an error, not a silent resample.

`Output::start` checks the engine's shape before any device is opened, builds a target slot for
every parameter the engine declares, selects a device and configuration, builds a typed stream
for each handled sample format, and moves the engine into the callback. The callback drains at
most 128 queued scheduled events, passes each drained event to the engine once (the engine
retains the future ones), splits a callback larger than the prepared block into sub-blocks,
collects the target changes the writer published, calls the engine with targets and events,
converts planar `f64` to the device's interleaved format with `dasp_sample`, replaces a
non-finite sample with zero, and publishes peaks, clip count, callback count, frames, errors and
dropped events. It does not allocate, lock, log, read a file or open a device. The
`OutputHandle` gives the control side the target handle, the event producer, the status atomics
and a copy of `OutputInfo`; the cpal stream stays with its owner. The queue producer and the
target table's writer lock are control-side only; the callback never takes either.

`Duplex::start` adds an input stream on the same device for an engine with external input
channels. It checks the engine's shape and rate before opening anything, selects an input and
an output config that both match the engine rate, and builds the output callback with the
target, event and plan paths plus the input callback over a bounded ring. The ring holds a
caller-chosen number of frames per channel (default four prepared blocks, never less than one
block). The input callback converts every handled sample format to `f64` and pushes whole
frames; the output callback pulls frames into preallocated planar scratch, zero-fills a short
block and counts the frames that were missing, and drops the newest frame on an input overrun
and counts it. Each stream records its own callback and capture/playback instants on
`OutputStatus`; the two stream clocks are not assumed to share an origin, so the adapter never
subtracts one from the other. `DuplexHandle` delegates targets, scheduled events, plan install
and retired-plan reclaim, and exposes both negotiated formats.

Device selection is typed: `DeviceSelection::Default`, `Name` or `Id`. `output_devices` exposes
the backend identity where available, with manufacturer, driver, typed kind/interface, address
and direction support; the default flag prefers identity and falls back to the display name
visibly when the backend exposes no identity. Stream errors are classified from cpal's
`ErrorKind` into `StreamError` and reported with their source through `OutputStatus::last_error`
and `recovery_needed`; the handles expose the same typed reason. A control side that sees a
recovery-suggesting error drops its stream and opens a replacement with `Output::restart` or
`Duplex::restart` (the old stream stops before the new one opens, and the callback only
records). `DeviceChanged` is reported but is not a rebuild suggestion; the owner decides
whether to follow a default change.

`Capture` opens an input-only stream with a bounded interleaved recording ring; the control
side drains it with `CaptureHandle::read`, and `input_devices` lists the input endpoints that
can be selected by default, name or stable identity. The loopback example
(`crates/vn-audio-io/examples/loopback.rs`) plays a known stimulus through `Output`, records it
through `Capture` and hands the pair to `measure_round_trip`.

This implementation is output, full-duplex and capture-only on cpal's baseline host. There is
no device recovery proved on real hardware yet, no clock calibration, no sample-rate conversion,
no dither, no recorded hardware loopback row and no high-rate or bit-perfect Windows path.
Output and input errors are counted separately; no callback reopens a device. A denied
real-time priority promotion is reported by the host, not guaranteed.

### 2.4 Reference consumer

The Audio screen opens a stream **silent**: both voice envelopes are prepared with their gates
closed, and `Play signal` is the only thing that opens them. `Stop signal` closes both gates and
lets the envelopes release without closing the stream. Each voice is `Signal → Envelope →
ChannelStrip`; the two enter a `Mixer` whose master gain sits on the master row, then a
`DcBlocker` and a `Filter`. The page has source, frequency, ADSR, gain, pan, master gain, DC
blocker, filter type, filter form, logarithmic cutoff, Q and the transport.

Every control's label, unit, range, default and choice list comes from `vn-audio` descriptors.
The page's numeric, log, pan, choice and switch controls are generic over a descriptor; the
layout is bespoke, the parameter surface is not. The output meter is the stereo meter drawn in
[`mockups/audio-meter.html`](mockups/audio-meter.html), with peak holds and a clip latch on the
control side. The accepted [`mockups/audio-mixer.html`](mockups/audio-mixer.html) remains the
design reference for the mixer page. The A2 page proposal is
[`mockups/audio-a2.html`](mockups/audio-a2.html); it keeps that composition and adds the
engine strip, per-node stable keys with latency and tail, the ADSR curve and the
prepared-graph transition. The page is implemented since 0.4.8 for A2. 0.5.0 added the existing
**Signal & mixer** page and a compact **Analysis** page with a live L/R spectrum, selectable
512–4096-frame Hann windows and 0/50/75/90% power smoothing; the development line after 0.5.1
adds the **Synth** tab first, over a separate 32-voice prepared graph whose allocation limit
defaults to 16 (keyboard/allocator,
two shared LFOs plus one per-voice LFO, three envelopes, a sixteen-row matrix, oscillator stack,
per-voice filter and the master effects chain). The design record
is [`AUDIO-UI.md`](AUDIO-UI.md) with [`mockups/audio-studio.html`](mockups/audio-studio.html).
The spectrum is computed by the separate [`vn-audio-analysis`](../crates/vn-audio-analysis)
crate from a bounded `vn-audio-io` output tap; `vn-audio` itself still has no FFT API or
analysis scratch, and the device callback only copies frames into an SPSC ring.

The Signal & mixer tab is still a fixed two-voice shape. The page can prepare a filter-node
replacement and install it at a cut or fade, but it does not author an arbitrary graph:
changing that shape itself is a build change, not an in-place edit. The Synth tab owns a fixed
32-voice shape built from `VoiceBuilder` whose allocator limit is 1–32; switching between Synth
and Signal & mixer installs the matching prepared plan at a block boundary.

### 2.5 Evidence

The audio tests live in [`crates/vn-audio/tests/`](../crates/vn-audio/tests) and share rendering
and measurement helpers. They drive the public engine API and contain no platform code, so the
same test binaries run on all three platforms in the gate.

- `sources.rs` measures a sine's harmonic residual, the alias power of the triangle before and
  after PolyBLAMP, the spectral slope of white, pink and brown noise, the high-band change from
  the noise filter's frequency, DC and impulse positions, and the zero-crossing-rate rise of the
  sweep. At 48 kHz the noise slopes are measured at about 0, −3.2 and −6.1 dB/octave; the
  triangle's alias power at 5 and 10 kHz is at least 8 dB below the naive shape.
- `processing.rs` measures per-channel gain and pan, the mixer sum and master gain, one-pole
  and biquad low-pass/high-pass/band-pass/notch responses at cutoff, the biquad stopband, the
  DC blocker and its bypass, the ADSR levels at sample-accurate times, and a smoothed gain
  change. The filter cutoff response is also measured at 44.1 and 96 kHz. The cutoff responses
  land at −3.01 dB, the test's stopband is below 0.2 amplitude and its passband above 0.95.
- `parameters.rs` checks that every reference processor declares self-consistent metadata, that
  its ids match the event constants, and that the page labels, units, ranges and choice labels
  are the engine's values.
- `control.rs` checks the sorted parameter map, initial and post-target readback for every
  reference node, target-before-scheduled-event ordering, rejected targets, duplicate-target
  resolution, snapshot restore, every reference target surviving reset, and an open gate
  restarting the envelope after reset.
- `schedule.rs` checks the absolute timeline: future retention, exact frame application, frame
  and arrival ordering, same-frame last-writer resolution at 44.1, 48 and 96 kHz, block-end
  boundaries, late and invalid events, finite out-of-range values and their safety clamp, a
  full schedule, the zero-frame no-op, and reset clearing pending events while keeping targets
  and cumulative drop counters.
- `offline.rs` checks the public driver: it starts at the current frame, retains future events
  across calls, copies external input over several blocks, leaves output beyond the span
  untouched, rejects bad buffer shapes before rendering, and does not apply controls on a
  zero-frame span.
- `no_alloc.rs` runs the render path under `assert_no_alloc`: a gain, a signal generator, the
  full two-voice mixer/filter chain with scheduled events, and the chain with parameter targets
  over 64 consecutive blocks. It also guards plan install and fade, including a 256-install
  alternating cut/fade soak that reclaims every retired plan.
- `conformance.rs` renders one full-chain fixture through block partitions and preparation sizes
  at 44.1, 48 and 96 kHz. The absolute schedule includes the frames on both sides of block
  boundaries and the last frame; every output sample is compared bit for bit. A second test
  compares direct, mixed-partition and `Engine::render_offline` renders with the same targets and
  schedule at all three rates. A third compares those same three drivers around a plan install -
  state-retaining cut, fresh cut and a 96-frame fade spanning blocks - at all three rates.
- The `vn-audio-io` target table has its own unit tests for bursts, same-value rewrites and
  rejected addresses. Its callback render function is exercised under `assert_no_alloc`, with a
  target applied through the table, the scheduled-event queue, sub-blocks and the conversion
  path, and again for a saturated event queue over a 2,000-callback run and every handled
  output format. The full-duplex render over the input ring and the input conversion for every
  handled format are guarded too; the ring tests cover overrun, underrun and shape refusal. The
  device tests cover identity-first default matching with a name fallback, the typed selection
  and metadata mapping, every classified stream error and the recovery advice; the control-side
  restart operation is part of the same surface. The latency measurement tests cover known
  delays at 44.1, 48 and 96 kHz, the median/spread report, the settled external path and every
  refusal; the A3.4 stress tests cover the saturated input ring and a 2,000-callback
  full-duplex run under the allocation guard. The capture tests cover the interleaved recording
  drain and the shape/ring refusals before device work; `examples/loopback.rs` is the manual
  hardware measurement path. The optional `alloc-guard` feature wraps the cpal callbacks in the
  allocation guard, and `examples/soak.rs` is the long-run harness; a 3-second guarded real
  output smoke on Windows WASAPI shared passed with 302 callbacks and no allocation abort.
- `benches/render.rs` is the dependency-free measurement harness. It records wall time and fixed
  node I/O on a named machine, separately from the correctness gate, and includes a
  compensated-parallel row measuring the compiler's alignment lines.
- The CI gate runs the tests on Ubuntu, Windows and macOS. That proves compilation and the
  platform-neutral engine tests; it does not exercise a real audio device.

The check map, definitions and first baseline are in
[`AUDIO-CONFORMANCE.md`](AUDIO-CONFORMANCE.md); the manual hardware procedure is in
[`AUDIO-DEVICE-PROTOCOL.md`](AUDIO-DEVICE-PROTOCOL.md).

What the evidence does not establish is as important as what it does:

- It deliberately does not assert wall-clock throughput. The gate uses an unoptimised test
  profile, so a timer there would measure the machine rather than the engine. The separate
  benchmark records a baseline from one named machine; no performance budget exists yet.
- The allocation guard covers the engine chains, the target path, plan install/fade, the
  callback render body (including a saturated queue, a 2,000-callback run and every handled
  output format), the input conversion for every handled format and the full-duplex render over
  the input ring. It does not cover the cpal closure itself or a real-device callback, and a
  third-party `Processor` may allocate, block or panic despite the documented duty.
- `Engine::reset` is deliberately DSP-only: its tests now assert that parameter targets persist.
  A caller that wants a previous parameter set writes it through the target rail; a fresh
  prepared graph needs a new engine.
- The one hardware run was an earlier single-generator slice on a real S/PDIF endpoint: 48 kHz
  stereo, 2-channel `f32`, a callback buffer reported as 480 frames, zero device errors and a
  peak that matched the gain setting. The current two-voice chain has engine measurements but
  has not had a new hardware run there. macOS and Linux are compiled and tested by the gate and
  have no hardware run in this change.
- The meter and clip counters are diagnostics, not a measurement of true peak or a continuous
  record. A peak is published for the last callback, and a clip is a sample above full scale.

## 3. Contract and the current position

This is the standard the audio work is held to. The **Now** column describes this tree, so a gap
cannot be mistaken for a delivered guarantee.

| Contract | Now |
| --- | --- |
| **Signal and blocks.** Planar `f64` views over caller-owned buffers; fixed channel counts; exact engine rate; no hidden channel or rate conversion. | Delivered. |
| **Graph.** Build then render; connections validated; scratch buffers and `prepare` off the audio thread; one source per input, fan-out, acyclic. | Delivered; no reordering; latency compensation is compiled into the plan. |
| **Time.** One monotonic sample time for rendering, events and transport; an event names an absolute sample; callback chunking is delivery, not meaning. | Partial: the absolute schedule, retained future events, public offline driver and callback-safe ordering are delivered; transport remains. |
| **Control.** One rule for ordering, duplicate, invalid and out-of-range events; defined smoothing; a final target that is not lost under queue pressure; parameter state that can be read for save and restore. | Delivered for the A1 contract: target rail, scheduled-event ordering, compiled parameter map, readback, DSP-only reset and snapshot restore through the target rail. No serialized snapshot format is promised. |
| **Graph lifecycle.** A running graph can be replaced at a block boundary without allocation or a lock on the audio side; node identity and parameter state survive the owner's edit. | Delivered for A2: stable keys, the `GraphPlan`/`Engine` split, block-boundary install, cut/fade, cut-time retention, the adapter replacement/return queues, stable-key target carry, timing reports, the click test, the rebuilt Audio page, the direct/split/offline install comparison, the 256-install allocation-guarded soak and the compensation benchmark row. |
| **Latency.** Nodes declare latency and tail; the engine reports path latency, compensates parallel paths and exposes the result to adapters. | Delivered for A2 metadata and compile-time alignment. A3.3 delivers the correlation measurement core (`measure_round_trip`, `LatencyReport`), which keeps the measured round trip, the recorded external path, the device path and the spread separate; the hardware loopback row and the verified clock relation are A3.5. |
| **Render path.** No allocation, lock, log, blocking call, I/O or panic; bounded work; no trust beyond the documented processor contract. | Partial: the engine chains, target path, schedule, plan install/fade and callback render body are guarded, including a saturated event queue, a saturated input ring, a 2,000-callback full-duplex run and every handled input/output format; the cpal callback closures are wrapped by the optional `alloc-guard` feature, and a 3-second guarded real output smoke passed with 302 callbacks. The real input callback and a long device run remain unverified; a node's contract is trusted. |
| **Device.** Output and capture, negotiated rates and formats, a device clock, recoverable stream loss, stable device identity and measured latency. | Partial: baseline output, full-duplex and capture-only paths at the exact engine rate; bounded input rings with overrun/underrun counters; separate per-stream timestamp observations; typed device selection with stable identity, structured metadata and input/output device listing; classified stream errors and a control-side restart procedure; a capture recording surface and a correlation measurement core. No hardware recovery proof, no clock calibration, no recorded hardware loopback row and no hardware matrix yet. |
| **Rate conversion.** Explicit at an adapter edge with a stated quality and latency; no hidden resampling. | Missing as policy; opening at the exact engine rate is the only path. |
| **Diagnostics.** Every peak, clip, drop and error value names its observation window and is not confused with a conformance measurement. | Partial: peaks are for the last callback, clip is a sample count above full scale, some drops are counted, and the page samples the values. |
| **Evidence.** Correctness and invariance in the gate, stress, separate performance budgets, a named-hardware matrix and soak. | Partial: DSP measurements, A0–A2 conformance and allocation tests, the CPU baseline including the compensation row, and the short install soak; no performance budget, hardware matrix or device soak. |
| **Extension and licence.** In-process nodes under contract; no sandbox; no `unsafe` in our sources; MIT audio crates; optional adapters. | Delivered as a boundary; plugin hosts are unbuilt. |
| **Stability.** `0.x` until a second real audio consumer reviews the API; semantic changes are documented. | Stated, not yet exercised. |

Some limits are deliberate, not gaps:

- A node input accepts one source. Mixing is an explicit `Mixer`, not implicit fan-in.
- The top-level graph is a DAG. Feedback is inside a processor, where its delay is explicit;
  graph-level feedback needs a delay-bearing cycle semantic and is not implicit.
- The engine runs at one sample rate. Rate conversion belongs at an adapter boundary with a
  declared quality and latency; the engine does not hide it.
- Built-in parameter metadata is static. Dynamic metadata for a loaded plugin belongs to the
  adapter's registry unless a second consumer justifies changing the core interface.
- Flat channel counts are the engine's contract. Speaker layout, channel naming and an
  N-channel meter are adapter or consumer concerns until a format needs mapping.
- The reference voice is a set of node demonstrations, not a synth. The engine's own voice
  policy and modulation primitives are in scope under A7 ([`AUDIO-SYNTH.md`](AUDIO-SYNTH.md));
  presets, a sequencer UI, a modulation editor and a full instrument product remain application
  or adapter work.

## 4. Where the foundation needs revision

The current implementation is strongest where it is most foundational: no I/O in the engine,
preallocated blocks, typed refusals, measured DSP and an allocator guard. Adding more reference
nodes or adapters does not close the following.

1. **The event API is now an absolute schedule — resolved by A1.** The old block offset,
   callback drop and implicit next-callback convention are gone: the engine accepts
   `ScheduledEvent`s, retains future events and submits each callback's drained batch once; a
   target is separate and reaches the next block start. `Engine::render_offline` is the public
   deterministic planar-buffer driver over the same path. The producer remains best-effort for
   scheduled events and counts a refusal. The transport, MIDI and automation layers (A5) remain,
   and can now be built on the absolute coordinate. Reset is DSP-only, with parameter targets
   persisting through it.
2. **A graph has a stable identity and a prepared replacement.** `NodeKey` names the same
   logical node across builds, and control, readback and the target table use it. `NodeId`
   remains the compiled slot and the processor-facing `Event` address. A `GraphPlan` can replace
   the running graph at a block boundary, with a cut or an equal-gain fade and optional
   cut-time processor retention. The output adapter owns bounded replacement/return queues and
   a stable-key target table that resends surviving targets at the new plan's first block. The
   click test compares a mismatched cut with an equal-gain fade.
3. **Latency and tails are compiled, not guessed.** A processor declares its prepared latency
   and tail; the plan aligns parallel paths and output channels with preallocated delay lines,
   refuses a path-latency overflow, and reports the graph and per-node result. The device's
   measured round trip remains a separate A3 report.
4. **The real-time proof still has a boundary.** The allocation test covers the engine chains,
   the target path, plan install/fade, the 256-install engine soak, the callback render body
   for a saturated event queue, a 2,000-callback run and every handled output format, the input
   conversion for every handled format, the saturated input ring and a 2,000-callback
   full-duplex run. The optional `alloc-guard` feature wraps the cpal callback closures, and a
   3-second real output smoke passed under the guard with 302 callbacks. The real input
   callback and a long device run remain unverified. The `Processor` contract is trusted, not
   enforced. The claim should name exactly those limits, and tests should close the cpal driver
   path before it is repeated elsewhere.
5. **The device layer is the least proven part.** Full duplex and capture-only recording exist,
   with typed selection by stable identity, structured metadata, input/output device listing,
   classified stream errors, a control-side restart procedure, a capture recording surface and a
   correlation measurement core. There is still no hardware recovery proof, no verified device
   clock relation, no recorded hardware row and no hardware matrix. The two stream clocks are
   recorded separately rather than assumed shared. The one hardware run was an earlier slice and
   only on one platform.
6. **The plan was ordered backwards.** Decoding, MIDI and plugin hosts were placed before the
   offline render path, the clock and the graph semantics they depend on. An engine gets
   professional by making its time and control model true first, then adding adapters that
   inherit those guarantees.

## 5. What counts as done

A phase is not done because a crate compiles or a new node renders. The evidence classes are
separate on purpose:

- **Correctness in the gate.** Output against analytic references, known fixtures, block and
  callback split invariance, sample-rate coverage, boundary and invalid inputs. This is where a
  deterministic regression belongs. The gate keeps no wall-clock threshold.
- **Real-time in the gate.** The render path under the allocation guard, all built-in graph
  shapes exercised by that guard, the device callback path, queue saturation and a bounded-work
  test. The audits for I/O, clock, logging and unsafe stay in the gate.
- **Measurement outside the gate.** CPU per frame, real-time factor, memory per graph and block,
  jitter and dropouts on a named machine and build. Budgets are set after a baseline, not
  invented; a regression shows in the benchmark, not as a flaky unit test.
- **Device evidence.** A hardware record names OS, backend, device, driver, sample rate, buffer
  size, channels, format, build and duration. Opening, closing, default-device change, unplug
  and replug, error counters, latency and soak belong in it. A platform is claimed only after
  its row passes.
- **API review.** A second real audio consumer, or a future host adapter if hosting is revisited, is the
  point at which the public semantics are reviewed. Until then the audio crates stay `0.x`; a
  change that alters the contract updates this page and carries an upgrading note.

## 6. The plan

The phases are local to the audio work and do not reuse the suite's `M` numbers. A phase ends
at its exit condition, not at a release number. The order is deliberate: the pure engine first,
then the device boundary, then adapters that depend on both.

### A0 — Evidence baseline (delivered 2026-12-14)

No public API change. The phase built the conformance harness that renders one prepared graph
through a single block, split blocks and a test-side driver; added the dependency-free
measurement harness; and wrote the device test protocol. The terms, check map and baseline are
recorded in [`AUDIO-CONFORMANCE.md`](AUDIO-CONFORMANCE.md); the hardware procedure is in
[`AUDIO-DEVICE-PROTOCOL.md`](AUDIO-DEVICE-PROTOCOL.md).

**Exit (met).** Every contract row above has an executable check or an explicit tracked gap;
the named machine has a CPU and node-buffer baseline; the protocol names configurations and
pass criteria. The reset question found while building the harness is settled by A1: reset is a
DSP reset, not a parameter reset.

### A1 — Sample clock and reliable control

Give time a single absolute sample coordinate. Move ordering, duplicate, invalid, out-of-range
and same-sample conflict rules into one defined control contract. Keep a parameter's final
target independent of queue pressure, and make parameter state readable for a later restore.
Introduce a public offline render driver that uses the same prepared graph and event semantics
as a live render. Keep chunking a delivery detail, not a semantic one.

The timing, target-rail, readback, reset and offline-driver semantics are settled in
[`AUDIO-CONTROL.md`](AUDIO-CONTROL.md). **A1 is delivered (2026-12-15):** the target rail,
compiled parameter map, target readback, `OutputHandle::set_parameter`, DSP-only reset, the
absolute scheduled timeline, retained future events, ordering and overflow rules, the callback
that submits an event once, and `Engine::render_offline` with typed buffer refusals. The direct,
split and offline conformance paths are compared bit for bit with the same targets and schedule
at 44.1, 48 and 96 kHz.

**Exit (met).** The same graph and schedule produce the same result through direct, split and offline
rendering; a full queue or a callback boundary cannot lose the final target; invalid, duplicate
and same-sample inputs have documented outcomes and tests at 44.1, 48 and 96 kHz; the render
path still allocates nothing. No transport, tempo or MIDI protocol is part of this phase.

### A2 — Graph lifecycle, state and latency

Two slices of one graph contract. First, make a running graph replaceable at a block boundary:
prepared off the audio thread, swapped without allocation or locking in the callback, old graph
returned for destruction off the audio thread, parameters and state handled explicitly. Give
node identity a lifetime beyond one build. Second, add node latency and tail metadata, graph
path latency, compensation for parallel paths and the reported value an adapter needs.

The A2 contract, the recorded A2.0 decisions and the implementation order are in
[`AUDIO-A2.md`](AUDIO-A2.md). **A2 delivered (2026-12-15):** stable `NodeKey` addressing, the
`GraphPlan`/`Engine` split, block-boundary install, cut/fade, cut-time processor retention,
the adapter-owned replacement/return queues, stable-key target carry, latency/tail metadata,
compile-time alignment, graph reports, the click test, the callback timing status and the
rebuilt Audio page are in the tree, with the direct/split/offline install comparison at three
rates, the 256-install allocation-guarded soak and the compensated-parallel benchmark row. The
plan keeps the engine pure and the replacement transport at the adapter boundary; it does not
add platform code.

**Exit (met).** A known-delay node is compensated to a null result at the aligned offset and
the latency report is correct; a swap under load does not allocate on the audio side, clicks in
a defined transition test or drops the owner's parameter state; snapshot and restore match; the
old graph is freed on the control side. A test that asserts no real-time allocation covers the
swap itself.

### A3 — Device truth

Add capture and full-duplex operation. Use the device callback's timestamps as the device-side
clock and make block boundaries and xruns observable. Give devices a stable identity where the
backend exposes one, recover a lost or default-changed device on the control side, and measure
latency instead of deriving it from a buffer size. Put the callback and conversion path under
the allocation guard. Decide the rate-conversion boundary here: the engine stays single-rate,
so conversion is an explicit adapter with its own quality and latency report.

**Progress (2026-12-15).** A3.0's decisions are recorded. A3.1 capture and clock, A3.2 identity
and recovery, the A3.3 measurement core and the A3.4 guard/stress close are delivered. The A3.5
capture-only recording surface, input-device listing, loopback example, instrumented callback
guard and soak harness are delivered; a 3-second guarded real output smoke passed with 302
callbacks. **The recorded hardware rows and the 24-hour soak remain**, together with the
real-device validation of the input callback and platform-neutral slices.

**Exit.** Input and output run together; unplug, replug, default-device change and a stream
error recover without the callback reopening a device or leaking a stream; test the callback
path under the allocator guard and queue saturation; the first hardware rows have a 24-hour
soak; a rate mismatch is a named adapter decision, not an implicit error. No bit-perfect claim
is made without a tested path.

The Windows/macOS/Linux order, the backend questions and the first concrete work are in
[`AUDIO-PLATFORM.md`](AUDIO-PLATFORM.md). A2 is platform-neutral; A3 is where device claims
begin.

### A4 — File and rate adapters

Add a bounded file decoder and encoder, playback and recording through the same engine, and a
sample-rate converter behind an explicit adapter. An offline driver already exists from A1;
this phase adds content and conversion, not a second renderer. Keep codecs, file I/O and
resampler dependencies out of `vn-audio`. The A4.0 decisions, delivered slices, test matrix and
remaining work are in [`AUDIO-A4.md`](AUDIO-A4.md).

**Progress (2026-12-15).** A4.1's in-crate bounded RIFF/WAVE codec is delivered in
`vn-audio-file`: PCM 8/16/24/32 and IEEE float 32/64, including WAVE_FORMAT_EXTENSIBLE, with
streaming decode/encode, limits, typed errors, lossless round-trip and partition-invariance
tests. A4.2's offline playback/recording session over `Engine::render_offline` and its bounded
live file-source/sink ring processors are delivered; the live processors' render path is under
the allocation guard. A4.3's explicit `vn-audio-rate` adapter is delivered with
`Fast`/`Balanced`/`High` profiles, a 1:1 bypass, quality measurements and a latency/tail/flush
report. 0.5.0 adds optional FLAC and
`vn-audio-session`, the file+rate+device composition with separate declared/measured latency.
**Remaining:** other compressed formats and a sample corpus; the device session has no
automated hardware test. No new hardware claim is made.

**Exit.** A same-rate lossless fixture round-trip is bit-exact; streamed decode and encode are
bounded in memory; resampling has an independent quality and latency report; an adapter reports
its latency into the engine contract; the engine crates have no codec or file dependency.

### A5 — Musical time and automation (host adapters deferred)

Add MIDI input timed to the sample clock, transport and tempo mapping, and automation on the
schedule from A1. Plugin hosting (VST/AU/LV2/CLAP) is deferred by product decision and is not
scheduled in this line. If it is ever revisited, a host adapter must be a separate crate and a
separate implementation of the contract; dynamic plugin metadata belongs at that edge. The
VST3 SDK is not offered under the permissive terms of these crates and would need a recorded
licence decision before implementation.

**Exit.** MIDI and automation events land on the correct sample across a block boundary;
transport and tempo mapping pass seek and tempo-change tests. No plugin SDK becomes a
dependency of `vn-audio` or `vn-audio-io`. Hosting is not an exit condition while it is
deferred.

### A6 — Backend quality

Only after the engine and device contracts are stable: WASAPI exclusive mode, ASIO, PipeWire,
JACK and the other Linux paths as separately enabled backend work; integer-output dither and
true-peak measurement policy; verified real-time priority and jitter. Each is a feature or
feature set with its own licence, build and hardware cost.

**Exit.** Every claimed platform and backend has passed the device matrix and a soak; the
limitations of each are printed in the device information; dither has a test at integer
formats; a denied priority request is visible; no claim of exclusive mode, bit-perfect output
or hard real-time is made beyond what the record shows.

### A7 — Polyphonic synthesizer core

The engine gains the policy and audio-rate primitives a synthesizer needs while staying a pure,
bounded, real-time library: a fixed voice allocator, note-to-frequency mapping, modulation
sources such as an LFO, an oscillator stack, a bounded modulation matrix, filter/envelope
expansions and a control-side voice builder. The full comparison, slices and exit conditions are
in [`AUDIO-SYNTH.md`](AUDIO-SYNTH.md). A7.1 (voice allocation with sustain, mono/legato and
portamento), A7.2 (the LFO generator), A7.3 (the audio-rate modulation matrix with live signed
row depths and per-voice routing), A7.6 (the voice builder and note-event atlas, whose default
template carries a shared LFO, a per-voice filter and velocity gain) and the first A7.4 oscillator stack
(`OscStack`) are in 0.5.0. 0.5.1 adds twelve periodic waveforms (including Helm's step and pyramid
families) and a sub-oscillator shuffle; the Helm-shaped Audio page proposal is in
[`AUDIO-HELM.md`](AUDIO-HELM.md). The development line after 0.5.1 delivers the H1 Synth tab and
the first H2 voice-parity slices: two shared LFOs plus one per-voice LFO, three envelopes
with envelope-time targets and graphical editing, seeded noise, sub octave, two full
oscillators with transpose/tune/unison/detune/harmonize, bidirectional cross modulation,
integrated mixer levels, 12/24 dB low/high/band, blended-pass and low/band/high shelf
filters, drive, invertible keytrack, envelope depth, and a measured harmonic/alias profile.
The H3 effects slice adds `Distortion`, `Delay`, `Reverb`, `Formant` and `Stutter` to the
master tail, the default Synth template grows to sixteen matrix rows, `ModulationReadback`
publishes live sources per voice, and `OscStack` gains feedback transpose/tune. The same H3
slice adds the 32-step `StepSequencer` on matrix row 16, the `Arpeggiator`, the application's
versioned `SynthPatch` bank, and the MIDI 1.0/MPE byte parser with pitch-bend range. The
analysis slice adds an amplitude-envelope readback slot and a selected-voice envelope trace on
the Synth page. The Oscillators, Sub, Mixer, Filter, Envelopes, LFOs, Modulation, Feedback,
Effects, Time/pattern, Presets, Input and Analysis comparison rows are marked done in
[`AUDIO-HELM.md`](AUDIO-HELM.md). The reference application's operating-system MIDI input
adapter is delivered; an A5 musical-time transport remains open, and hosting is deferred.

**Exit.** A fixed-capacity allocator compiles note on/off into voice assignments without
allocating after construction; an LFO renders each declared waveform allocation-free and
sample-accurately; the oscillator stack renders its unison, modulation, sync, feedback and
saturation path without allocating; the modulation matrix routes audio-rate sources into
oscillator frequency, filter cutoff/Q, gain and pan while target processors apply their own
bounded scale; the voice builder and atlas turn allocator assignments into gate/frequency
events without allocating after preparation. Later slices add the wider oscillator/filter
expansions, the five effect nodes, preset/state work and the MIDI/transport path through A5.
Host adapters are deferred on request. The existing allocation guards, graph install tests and
pure-crate audits still pass, and no synth node gains I/O, `unsafe` or a device dependency.

## 7. Risks and decisions

| Risk | Why it matters | Mitigation |
| --- | --- | --- |
| The reference screen drives the API. | The demo is one fixed consumer; designing the engine for it hides adapter needs. | The contract and tests stand ahead of the screen. A second real audio consumer reviews the API; app features stay in the app. |
| Time is changed too late. | MIDI, automation, transport and latency compensation would be built on a block convention and then rewritten. | A1 delivered the absolute coordinate before adapters; no new scheduling feature is built on the old block frame. |
| Latency and lifecycle cross every interface. | A plugin host needs both, and retrofitting either changes node and graph contracts. | A2 defines node metadata and swap semantics before adapter work; known-delay and swap tests are the gate. |
| Hardware variation outruns the evidence. | A baseline host can pass one machine and fail another. | A named matrix, a written protocol, soak records and per-backend opt-in builds. |
| A plugin licence conflicts with the MIT boundary. | A host SDK can bring its own licence and dependency tree. | Hosting is deferred. If revisited, the adapter remains a separate crate and needs a recorded licence decision before implementation. |
| Performance is never budgeted. | Correctness tests say nothing about a missed deadline. | A measurement harness and a baseline in A0; budgets after measurement, outside the correctness gate. |
| The foundation generalises beyond its consumers. | A large node catalogue or an in-engine timeline turns an engine into a framework. | Deliberate limits above; adapters outside the core; a change needs a named consumer. |
| Third-party processors are trusted. | The engine cannot promise a panic-free or allocation-free third party. | State the boundary; test our nodes and callback; plugin sandboxing stays a non-goal. |

The plan relies on these decisions:

- The engine has one sample rate; rate conversion is explicit at an adapter edge with a stated
  latency.
- The engine graph is an acyclic plan with one source per input and explicit mixing; feedback is
  inside a node with an explicit delay.
- Built-in parameter metadata is static; dynamic plugin metadata stays with the adapter.
- In-process processors are trusted; there is no sandbox promise in these crates.
- A hardware, latency or quality claim is made only with a record behind it.

Decisions still open, each due before its phase: the automation-lane interface (A5); the stable
device-identity source on each backend (A3); and the resampler, codec and lossless-format
dependencies (A4). Hosting decisions are deferred with hosting. The A2.0 decisions in
[`AUDIO-A2.md`](AUDIO-A2.md) (state transfer, fade law, tail aggregation, handoff ownership and
stable-key addressing) are delivered.

## 8. Dependencies and licences

| Dependency | Licence | Why it is here |
| --- | --- | --- |
| `cpal` 0.18 | Apache-2.0 | The cross-platform baseline device layer: WASAPI/CoreAudio/ALSA, event callbacks and timestamps, thread-priority request. It carries the FFI behind a safe API. |
| `rtrb` 0.4 | MIT OR Apache-2.0 | The wait-free SPSC queue between the control side and the callback; the live file source/sink uses the same ring. Not invented here. |
| `rubato` 5.1 | MIT OR Apache-2.0 | Explicit streaming sample-rate conversion in `vn-audio-rate`; the adapter adds named profiles, a 1:1 bypass and a latency/tail report. |
| `flac-codec` 1.3 (optional `flac` feature) | MIT/Apache-2.0 | Lossless FLAC integer-PCM encode/decode in `vn-audio-file`. The crate forbids unsafe; no FLAC dependency enters the engine, device or rate crates. |
| `rustfft` 6.4 (control-side analysis only) | MIT OR Apache-2.0 | Fixed-window FFT for `vn-audio-analysis`; it is not linked into `vn-audio`, `vn-audio-io` or `vn-audio-file`. The analyzer preallocates its plan and scratch and its `push` path is allocation-guarded. |
| `assert_no_alloc` 1.1 (tests only) | BSD-1-Clause | Fails a test if the render path calls the allocator. It is not linked into a playing build. |

The current DSP is deliberately small: the reference nodes plus the A7 voice allocator, LFO,
modulation matrix/VoiceSignal, `OscStack` (two full oscillators, sub, noise and integrated
levels), envelope delay/hold/curve, filter envelope and 24 dB/drive/keytrack filter, the
master-tail effects chain, modulation-source readback through the amplitude envelope, step
sequencer, arpeggiator, and the `VoiceBuilder`/`VoiceAtlas` polyphonic graph on the development
line. The reference application owns the versioned patch bank, control-side pattern/input
scheduling and selected-voice envelope trace; an operating-system MIDI input adapter is
delivered and plugin hosting is deferred. The resampler lives in `vn-audio-rate` and is used only
at an explicit adapter edge; codecs and file I/O live in `vn-audio-file`.

`fundsp`, `symphonia`, other compressed-codec adapters and the plugin adapters are
**candidate** dependencies of later phases, not commitments. `midir` 0.11.2 (MIT) is adopted
only by the reference application for MIDI input on its worker; its Linux ALSA range resolves
to the same `alsa-sys` link as the device crate, and no MIDI code enters `vn-audio`. The A4 WAV
container and sample
codec is implemented in-crate in safe Rust rather than delegated to a WAV dependency, so PCM
8/16/24/32 and IEEE float 32/64 share one bounded streaming path. FLAC uses the optional
`flac-codec` adapter; `rubato` was selected for explicit resampling. `symphonia` remains
deferred. Every new dependency must pass the licence policy, be optional for the consumer
that does not need it, and be reviewed for real-time safety when it is near the render path.
No codec, network stack or plugin SDK enters `vn-audio`; the engine remains without I/O.

The VST3 SDK is not offered under the permissive terms of these crates. Hosting is deferred on
request; no VST/AU/LV2/CLAP adapter is scheduled or offered in this line.

## 9. Non-goals

- A DAW application, arrangement view, mixer automation lane or general visual audio
  programming language. The engine may carry automation and transport data for an adapter; it
  does not own that product UI.
- A plugin GUI host, plugin sandboxing or a plugin marketplace in this foundation. In-process
  plugin processing is trusted code.
- A full synth or sampler product. The engine-level voice allocation and modulation primitives
  are in scope under A7; the reference application has the patch browser and pattern controls,
  while a product-grade modulation editor, plugin GUI and a broad sampler product remain
  application or adapter work.
- Network audio, streaming services and telemetry.
- VST2, DSD playback, mobile targets and a browser build.
- A hidden sample-rate converter, channel-layout/downmix policy or N-channel meter in the
  engine. Those are adapters or consumer features until a format forces a contract change.
- Hard real-time guarantees from a general-purpose OS, bit-perfect output on every path, or a
  true-peak claim without the measurement to support it.
- Reimplementing lock-free queues, resamplers or codecs that the ecosystem has under a
  compatible licence.

## 10. Next step

**A0, A1 and A2 are delivered:** the conformance harness, benchmark and device protocol are in
place, together with the lossless target rail, compiled parameter map, target readback,
DSP-only reset, the absolute `ScheduledEvent` timeline, its ordering rules, callback-safe
retention, the public offline driver, stable `NodeKey` identity, the prepared `GraphPlan`/`Engine`
split, block-boundary install with cut/fade and retirement, latency/tail metadata and
compensation, and the A2 conformance and measurement record. **A3 is in progress:** the
callback-guard slice, A3.1 capture and clock, A3.2 identity and recovery, the A3.3 measurement
core, the A3.4 guard/stress close and the A3.5 capture recording surface and guard/soak
harness are delivered; **the recorded hardware rows and the 24-hour soak are next**. Its
contract, decisions and slice plan are in
[`AUDIO-A3.md`](AUDIO-A3.md); its platform order and backend questions are in
[`AUDIO-PLATFORM.md`](AUDIO-PLATFORM.md). The A2 contract and evidence are in
[`AUDIO-A2.md`](AUDIO-A2.md) and [`AUDIO-CONFORMANCE.md`](AUDIO-CONFORMANCE.md). **A4 is
delivered in 0.4.9:** the bounded WAV codec core and file/live adapters in
`vn-audio-file`, the offline and live playback/recording sessions through the same engine, the
explicit `rubato` rate adapter in `vn-audio-rate` with named profiles and a latency/tail
report, and the A4 licence/notice record. The WAV codec supports PCM 8/16/24/32 and IEEE
float 32/64; 0.5.0 adds optional FLAC and the
`vn-audio-session` composition are added. Other compressed codecs and a sample corpus remain
deferred. The control-side MIDI parser, MPE channel routing, pitch-bend path and the reference
application's operating-system MIDI input adapter are delivered; plugin hosting is deferred
on request.
