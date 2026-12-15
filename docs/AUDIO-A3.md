# Audio A3 — device truth

**Status (2026-12-15).** In progress; the platform-neutral A3 slices ship in 0.4.8. The A3.0
decisions are recorded in section 3; the platform-neutral A3.4 allocation-guard/stress slice,
A3.1 capture and clock, A3.2 identity, default change and recovery and the A3.3 measurement
core are delivered. The A3.5 capture-only recording surface, input-device listing, loopback
example, instrumented callback guard and soak harness are delivered, and a 3-second guarded
real output smoke passed; **the recorded hardware rows and the 24-hour soak remain**. The cpal
capability audit is recorded in [`AUDIO-PLATFORM.md`](AUDIO-PLATFORM.md) §8. This page is the
contract for that phase and the order in which it is earned. The platform order is in
[`AUDIO-PLATFORM.md`](AUDIO-PLATFORM.md); the device procedure and evidence rules are in
[`AUDIO-DEVICE-PROTOCOL.md`](AUDIO-DEVICE-PROTOCOL.md). Section 10 is the solution summary and
the device runbook.

A0–A2 delivered a pure engine with a sample clock, a lossless target rail, a retained schedule,
stable node identity, a replaceable graph plan and compiled latency and tails. A3 is the first
phase that makes claims about a real device. The engine stays OS-neutral: `vn-audio` has no
device, thread, clock or platform API, and `vn-audio-io` is the only crate that opens a device.
A platform claim is a set of recorded hardware rows, not a build result.

## 1. Where the device layer is now

The tree has cpal-backed output, full-duplex and capture-only paths:

- [`output.rs`](../crates/vn-audio-io/src/output.rs) starts an output stream, mixes the engine
  in sub-blocks, converts planar `f64` to the negotiated interleaved format, and publishes
  peaks, callbacks, frames, errors, dropped events, installed/rejected plans, graph latency and
  tail through `OutputStatus`.
- [`duplex.rs`](../crates/vn-audio-io/src/duplex.rs) adds `Duplex`, its request and handle,
  the input format info, the bounded SPSC input ring (caller-chosen, default four prepared
  blocks), the overload counters and the per-stream timestamp observations. `Output` remains
  output-only; `Capture` is the separate capture-only stream.
- [`targets.rs`](../crates/vn-audio-io/src/targets.rs) owns the fixed stable-key target table;
  the callback never locks it.
- The callback render body is allocation-guarded, including through the A2 plan
  install/return path, the A3.4 saturated-queue, long-run and every-format tests, and the A3.1
  input conversion and full-duplex render over the ring.
- [`device.rs`](../crates/vn-audio-io/src/device.rs) lists output and input devices with a typed
  `DeviceSelection` (default, name or identity), stable backend identity where available,
  structured manufacturer/driver/kind/interface/address metadata, direction support and a
  deterministic default match (identity first, display name fallback).
- [`capture.rs`](../crates/vn-audio-io/src/capture.rs) adds `Capture` with its request, info and
  recording handle. The input callback writes interleaved `f64` frames into a preallocated
  SPSC ring; the control side drains it with `CaptureHandle::read`. The ring capacity is
  caller-chosen (default one second), a full ring drops the newest frame and counts it, and
  `Capture::restart` is a control-side replacement. `examples/loopback.rs` plays a known noise
  burst through `Output`, records it through `Capture` and hands the pair to
  `measure_round_trip`.
- Stream error callbacks classify cpal `ErrorKind` into `StreamError` and record the last
  `StreamFailure` (source and kind) plus the per-stream error count. `OutputStatus::last_error`,
  `OutputStatus::recovery_needed`, and the matching handle methods expose the typed reason.
  `Output::restart` and `Duplex::restart` stop the old stream and open a replacement on the
  control side; the callback never opens a device.
- There is no clock calibration, no measured round-trip latency and no completed hardware row.
  Each stream's timestamps are recorded separately and the report starts with the clock
  relation unmeasured.

The cpal 0.18.2 audit found the dependencies the adapter already carries can expose stable
`DeviceId`s, structured descriptions, input streams, per-stream callback/capture/playback
timestamps and typed error kinds (`DeviceChanged`, `DeviceNotAvailable`). It also found that
input and output are separate streams and that `StreamInstant` origins are not guaranteed shared
across streams. That finding shapes the decisions in section 3.

## 2. Required contract

| Property | Rule |
| --- | --- |
| Capture | An input stream delivers device samples in a bounded, preallocated path converted to `f64`; conversion and buffering allocate nothing on the audio thread. |
| Full duplex | An engine with input and output channels runs from both streams on one selected device at one sample rate. The output callback owns the render; input reaches the engine through the bounded path. |
| Device clock | The engine's render clock remains authoritative. The output stream's callback/playback instant is the device-side reference for block boundaries. The input capture instant is recorded separately; the adapter does not assume the two stream clocks share an origin. |
| Block and xrun observation | Block boundaries, input overruns, output underruns and stream errors are counted with a named observation window. A short buffer is zero-filled and counted, not spun on, and an overrun is dropped and counted, not silently queued. |
| Stable identity | A device is named by its backend identity where one exists, with its display name beside it. Selection by identity does not depend on a name being unique. A backend that exposes no identity says so. |
| Default change and recovery | A lost, changed or failed stream is visible to the control side as a typed reason. The callback records and never reopens a device; recovery stops and rebuilds on the control side and does not leak the old stream. |
| Latency | The engine's declared path latency and the adapter's stream observations are separate from a measured round trip. Only a capture or loopback with a known external delay may claim measured device latency. |
| Rate | The engine stays single-rate. A rate mismatch is a named adapter decision or a typed refusal; A3 adds no hidden resampling. |
| Real-time | The callback, conversion, ring push/pop, queue drain, target read, plan install/return and error observation allocate nothing, take no lock, log nothing, block on nothing and drop no owned plan on the audio thread. |
| Evidence | Correctness and allocation tests run in the gate on all three targets; device claims live only in hardware rows under the device protocol. |

## 3. A3.0 decisions (recorded 2026-12-15)

These are the decisions the cpal audit left open. They are recorded here and govern the adapter
types from A3.1 onward.

### A3.1 decisions confirmed

1. **Topology:** two cpal streams on the selected device, with the input callback pushing into
   a fixed-capacity SPSC sample ring and the output callback owning the engine.
2. **Clock:** the output callback's frame clock is the engine timeline; input and output
   timestamps are recorded separately, and no cross-stream subtraction is allowed unless a
   backend-specific shared origin is verified.
3. **Overload:** an input overrun drops the newest frame and counts it; an output underrun
   zero-fills the missing block and counts it.
4. **Ring capacity:** capacity is chosen by the caller at start, with a default of four prepared
   blocks and a minimum of one block.
5. **Public surface:** a dedicated full-duplex entry point for an engine with input and output
   channels; `Output` stays output-only; a capture-only public type is deferred until a consumer
   needs it.
6. **Input/rate shape:** input channels must match the engine's input channels and the input
   and output configs must match the engine sample rate before any device opens.
7. **Timestamps now, latency claim later:** A3.1 exposes per-stream timestamp observations and
   overload counters; a measured-latency claim waits for A3.3.

The table below keeps the recorded direction and the reason each decision was needed.

| Decision | Recorded direction | Why it cannot be assumed |
| --- | --- | --- |
| Full-duplex topology | Two cpal streams on the selected device: the input callback converts and pushes into a fixed-capacity SPSC sample ring; the output callback pulls, zero-fills a missing block and counts it; the output callback owns the engine. | cpal exposes no combined duplex stream. The two callbacks are separate threads and may drift; the ring and its counters make the handoff explicit. |
| Device clock | The engine timeline is the output callback's frame clock. The output `playback` instant is the device-side boundary reference; the input `capture` instant is recorded beside it. Never subtract one stream's `StreamInstant` from another unless a backend-specific shared origin has been verified and recorded. The report starts with `ClockRelation::Unmeasured`. | cpal documents that stream clock origins may differ, and some hosts start each stream at zero. A sample-order ring gives alignment relative to callback processing, not a physical capture-to-playback offset. |
| Capture buffering and overload | Fixed capacity chosen at start from frames per channel and channel count. Input drops the newest frame on overrun and counts it; output zero-fills a short block and counts the underrun. No allocation, no spin, no catch-up loop. | A growing buffer hides a missed deadline and moves latency unpredictably. The adapter must state what a missed block sounds and counts as. |
| Device identity and selection | Expose the backend `DeviceId` string when available beside the display name. Selection is a typed choice (default, name or identity); identity wins when present, and a name fallback is visible when the backend has no identity. | Display names are not unique and can change. `Request::device: Option<String>` cannot express the difference. |
| Default change and recovery | The stream error callback classifies `DeviceChanged`, `DeviceNotAvailable` and other errors into status. The adapter exposes the typed reason; the control side (the application or worker) owns stopping the old stream and rebuilding. The callback never reopens a device. A default change is observed and reported; the owner decides whether to follow it. | Recovery in the callback would allocate and block, and cpal's host paths do not behave identically. The adapter must hand the decision back to the owner. |
| Rate boundary | The input and output configs must match the engine and each other; a mismatch is a typed refusal. Conversion remains A4. | An implicit resampler would hide quality and latency behind the device adapter. |
| Latency claim | Report engine declared latency, negotiated buffer and per-stream timestamp observations separately. A measured round trip comes only from the hardware latency stage with a named external loopback and its external path recorded. A synthetic impulse/chirp is the deterministic test stimulus; an audio-sample corpus is content-test material, not a loopback instrument. | A buffer size or a timestamp difference is not a measured round trip, and a recorded sample cannot stand in for an external signal path. |
| Hardware matrix | Use the first row per platform in [`AUDIO-PLATFORM.md`](AUDIO-PLATFORM.md) §3 and the stages in [`AUDIO-DEVICE-PROTOCOL.md`](AUDIO-DEVICE-PROTOCOL.md); no platform is claimed until its row passes. | CI compilation and platform-neutral tests are not device evidence. |

## 4. Slices

### A3.1 — capture and clock (delivered 2026-12-15)

A capture path converts the device's interleaved input to planar `f64` through a fixed-capacity
ring, and a full-duplex path feeds an engine with external input channels from it. The output
callback remains the render owner. Each stream records its own callback and capture/playback
instants; the report exposes the observations and the overload counters, and starts with the
clock relation unmeasured. A missing input block is silence with an underrun count; an overrun
drops the newest input with an overrun count. The path stays allocation-free and lock-free.

**Delivered.** `Duplex::start` types the request, info, handle and engine shape. It checks the
engine and request before any device opens, negotiates input and output configs at the engine
rate, builds a bounded SPSC ring (caller-chosen, default four prepared blocks, minimum one
block), and runs the input callback and the output callback over it. `DuplexInfo`, `InputInfo`,
`InputTiming`, `OutputTiming`, `ClockRelation::Unmeasured` and the input counters are exported.
The ring drops and counts overruns, zero-fills and counts underruns, and the callback body,
output conversion, input conversion for every handled format and the full-duplex render are
under the allocation guard. Tests cover overrun, underrun, all input formats, the full-duplex
render over sub-blocks, and the shape refusals before device work.

**Tests owed to A3.5.** The real device is exercised only in the hardware rows. The
platform-neutral slice does not claim a measured clock offset, device latency or a long device
run.

**Exit.** Input and output run together through the engine; an underrun or overrun is visible,
counted and does not allocate, block or panic; the clock rule in section 3 is implemented and
tested at the ring and callback level; the engine remains single-rate.

### A3.2 — identity, default change and recovery (delivered 2026-12-15)

Expose stable device identity and structured description where cpal provides them, select with a
typed choice (default, name or identity), and make the fallback explicit. Classify stream errors
by `ErrorKind` and expose a typed reason to the control side. Add a control-side recovery
procedure that stops the old stream and opens a new one, without the callback touching a device.
A default-device change is observed and reported; the owner decides whether to follow it.

**Delivered.** `DeviceSelection::{Default, Name, Id}` is the request type for both `Output` and
`Duplex`; `OutputDevice` exposes the backend identity, manufacturer, driver, typed kind and
interface, address, direction support and a default flag that prefers identity over display
name. `select_device` resolves the typed choice or returns `UnknownDeviceId`/`UnknownDevice`.
The output and input error callbacks classify every cpal `ErrorKind` into `StreamError` and
record the last `StreamFailure` with its source; `OutputStatus` and both handles expose
`last_error` and `recovery_needed`. `Output::restart` and `Duplex::restart` drop the old
stream(s) before opening a replacement, on the control side, with a fresh engine; the callback
only records. `DeviceChanged` is reported but not in `recovery_needed`, so a default-device
change is followed only by an owner decision. The pure-data tests cover identity-first default
matching, name fallback, typed selection, the cpal kind/interface mapping, every error-kind
classification and the recovery advice. Hardware unplug/replug and default-change rows remain
A3.5; the real stream-release check is a hardware check.

**Exit.** A lost, changed or failed stream is visible and recoverable without the callback
reopening a device or leaking a stream; an application can select a device by identity and can
fall back visibly when the backend does not expose one.

### A3.3 — measured latency (measurement core delivered 2026-12-15)

Extend the per-stream observations with the external-loopback measurement procedure: play an
impulse or correlated signal, capture it on the input path, subtract the recorded external path
and report the device path at each supported buffer and rate. Keep the engine's declared
latency, the adapter's buffer observation and the measured round trip as separate numbers.
Report spread, not one sample. The instrument is a hardware loopback with a recorded external
path; a sample file is not a loopback and does not substitute for one. A deterministic
impulse/chirp is the test stimulus; a free instrument-sample corpus, if added, is content-test
material for later phases with its licence and provenance recorded beside it.

**Delivered.** `measure_round_trip` correlates a known stimulus with one or more captures and
returns a `LatencyReport` with the upper-median round trip, the recorded external path, the
resulting device path, the spread across captures, the capture count and the supplied
`ClockRelation`. It refuses a zero rate, empty or zero-energy input, zero captures, a zero
capture and a round trip shorter than the recorded external path. Tests cover known delays at
44.1, 48 and 96 kHz, multiple captures with a median and spread, and every refusal. The hardware
loopback capture itself remains A3.5: no hardware row has been recorded yet.

**Clock relation.** The report keeps `ClockRelation::Unmeasured` unless the backend's shared
origin has been verified or a calibration has been recorded. It never infers a relation from
two unrelated stream instants. Add the verified-relation and calibration variants only with
the hardware test that demonstrates them.

**Tests.** Timestamp arithmetic within one stream; the clock rule's refusal to subtract
unrelated streams without a recorded calibration; the protocol's latency stage with real
hardware. A buffer size alone never passes this slice.

**Exit.** The device path is measured with a named external loopback and recorded; the report
states the clock relation and the spread; no claim of measured latency exists from a buffer size
alone.

### A3.4 — allocation guard, saturation and stress (delivered 2026-12-15)

The callback render body is under `assert_no_alloc` for a saturated 256-event queue over a
2,000-callback run and every handled output sample format. A3.1 adds the input conversion for
every handled format, the full-duplex render over the ring and the overrun/underrun paths. The
A3.4 close adds a saturated input ring with its overrun count and drain under the guard, and a
2,000-callback full-duplex run whose input ring empties into counted underruns under the guard.
The cpal data and error callback closures are wrapped by the optional `alloc-guard` feature;
the binary must also install `assert_no_alloc::AllocDisabler` as its global allocator. A
3-second real output smoke under that guard passed with 302 callbacks and no allocation abort
(`examples/soak.rs`). The real input callback and a long device run remain A3.5; the
platform-neutral guard cannot see the driver on its own.

**Tests.** Existing callback, target, schedule, conversion and plan-install tests stay green;
input push/pop and full/empty ring paths are under the guard; the gate keeps no wall-clock
threshold.

**Exit (platform-neutral met).** The complete callback and conversion path is guarded,
saturation and a long run are explicit cases, and the boundary that still needs a real device is
named rather than implied.

### A3.5 — first hardware rows and soak (capture surface delivered 2026-12-15)

Record the first conservative row per platform as defined in
[`AUDIO-PLATFORM.md`](AUDIO-PLATFORM.md) §3: Windows WASAPI shared, macOS CoreAudio, and Linux
ALSA, at the stated rate, channel count and buffer. Run the device protocol stages: smoke,
signal, events and controls, lifecycle, latency and soak. Run one 24-hour soak per
platform/backend combination.

**Delivered.** `Capture` is the capture-only recording surface: typed input-device selection,
a bounded interleaved ring, control-side `read`/`pending`, input counters and timings, and a
control-side `restart`. `input_devices` lists input endpoints with the same identity and
metadata fields as outputs; `DeviceInfo` is the shared type and `OutputDevice` remains its
alias. `examples/loopback.rs` is the manual measurement path: it plays a known stimulus
through `Output`, records through `Capture`, reads `VN_AUDIO_OUTPUT`/`VN_AUDIO_INPUT` and
`VN_AUDIO_EXTERNAL_PATH`, and feeds the pair to `measure_round_trip`. The loopback
measurement is therefore runnable where an input endpoint exists.

The **guard and soak harness** is delivered: the optional `alloc-guard` feature wraps the cpal
data and error callbacks in `assert_no_alloc` (with the binary's `AllocDisabler` global
allocator); `examples/soak.rs` keeps a scheduled gain pattern running, reports counters at
intervals and uses `Output::restart` when a recoverable stream error is observed. A 3-second
real output smoke on Windows WASAPI shared ran at 48 kHz stereo `f32` on the default S/PDIF
endpoint with a reported 480-frame buffer: 302 callbacks, 145,536 frames, zero errors, zero
dropped events, zero restarts and no allocation abort. That is an instrumented observation,
not a protocol row: it has no capture, no signal analysis, no 24-hour duration and no input
path.

This development host reported two output endpoints and **no input endpoint**, so no
loopback/capture row was recorded and the 24-hour soak was not run.

**Tests and records.** The evidence is the protocol's record fields, not a unit test. A failed
or skipped row remains visible. An interrupted run is inconclusive, not a short soak pass.

**Exit.** The first hardware rows exist with the required record fields; lifecycle recovery is
demonstrated; the 24-hour soak has no unexplained counter movement or memory growth; the
limitations of each backend are written down.

## 5. Test matrix

At 44.1, 48 and 96 kHz where the claim depends on the rate:

1. capture conversion and ring push/pop allocate nothing and preserve sample order;
2. a full input ring drops the newest frame and counts the overrun; an empty ring zero-fills
   and counts the underrun;
3. a full-duplex engine receives known input and produces the same samples through different
   block partitions and preparation sizes;
4. input/output shape, rate and channel mismatches are typed refusals before device work;
5. device identity is exposed and selected where available, with a visible fallback where it
   is absent;
6. stream error kinds are classified, a control-side restart stops and replaces the stream, and
   the callback never reopens a device;
7. timestamp observations stay per stream; cross-stream subtraction is refused unless a
   verified shared origin is recorded;
8. the callback, conversion, ring and plan-install paths allocate nothing under a saturated
   queue and a long run;
9. the A1 and A2 suites stay green, including direct/split/offline equality, target priority,
   schedule retention, plan install/fade and latency/tail compensation;
10. every device claim is backed by a protocol row, with the external instrument and result
    recorded.

**Delivered for the platform-neutral portion:** A3.1 covers items 1–4 and the input half of
item 7; the full-duplex partition test runs at 44.1, 48 and 96 kHz. A3.2 covers items 5–6 at the
type and status layer: typed identity selection, the identity-first default match with a
visible name fallback, classified stream errors and the control-side `restart` operation.
A3.3 adds the measurement core for item 7 and item 10 at the algorithm level: a correlation
measurement that reports the detected round trip, external path, device path and spread while
keeping the supplied clock relation unmeasured. A3.4 covers item 8 for the platform-neutral
path, including the saturated input ring and the long full-duplex run. A3.5 adds the capture
recording surface and the instrumented cpal callback guard; a 3-second guarded real output
smoke passed with 302 callbacks. Item 7's verified relation, every recorded hardware row, the
stream-release check under a real device, the real input callback/long device run and item
10's recorded instrument remain. Item 9's unchanged suites stay green. The gate keeps no
wall-clock threshold.

## 6. Implementation order

1. **A3.0 decisions — recorded in section 3.** The full-duplex topology, clock rule, overload
   policy, identity selection, recovery ownership, rate boundary, latency claim and hardware
   matrix are recorded.
2. **A3.1 capture and clock — delivered.** The input conversion, bounded ring, full-duplex
   callback, timestamp observation and overload counters.
3. **A3.2 identity and recovery — delivered.** Device identity as a typed selection, structured
   metadata, typed error observation and the control-side `restart` procedure.
4. **A3.3 measured latency — measurement core delivered.** The correlation measurement and
   report are in; the hardware loopback capture and recorded instrument are A3.5.
5. **A3.4 guard and stress — delivered.** The saturated input ring, the long full-duplex
   callback run and the optional cpal callback guard are in; the real output smoke passed and
   the real input callback/long device run remain A3.5.
6. **A3.5 hardware rows and soak — capture surface and soak harness delivered.** `Capture`,
   `input_devices`, the loopback example, the `alloc-guard` feature and `examples/soak.rs` are
   in; the recorded rows and the 24-hour soak remain.

Each slice updates this page, the procedure or conformance record, and the changelog where the
contract changes. No A3 work adds a platform API or a device dependency to `vn-audio`.

## 7. Risks and limits

| Risk | Why it matters | Mitigation |
| --- | --- | --- |
| Two stream clocks drift or disagree. | A full-duplex graph can silently misalign capture and playback. | Keep the sample-order ring and count overruns/underruns; record per-stream timestamps; never subtract unrelated stream clocks without calibration. |
| Recovery is demanded from the callback. | Reopening a device allocates, blocks and can panic in the worst place. | The callback records a typed reason and the control side owns stop/rebuild; test the restart path separately from the audio path. |
| A device name is mistaken for an identity. | Two endpoints can share a display name. | Expose and prefer the backend identity; state when the backend has none; keep name fallback visible. |
| A buffer size is reported as latency. | It is not a measured round trip and changes with the host. | Separate declared engine latency, buffer observation and measured loopback; only the last is a latency claim. |
| Hardware variation outruns the matrix. | One machine can pass while another fails. | A named matrix, a written protocol, per-backend opt-in builds and visible failed/inconclusive rows. |
| The adapter hides a resampler or format choice. | Quality and latency would be untraceable. | One engine rate; match configs or refuse; conversion is the explicit A4 adapter. |
| The guard is mistaken for a device-soak proof. | The platform-neutral guard cannot see a driver's callback. | The guard covers the body and ring; the real callback and long run stay in the hardware stage. |

## 8. Out of scope for A3

- File decoding and encoding and the explicit sample-rate converter (A4).
- MIDI, transport and tempo mapping, automation-lane UI and the CLAP-first host adapter (A5).
- Exclusive-mode, ASIO, PipeWire, JACK and other opt-in backends; dither, verified real-time
  priority and true-peak policy (A6).
- Bit-perfect output claims, plugin sandboxing, network audio and a multi-device graph.
- A device claim on a platform with no completed row.

## 9. Exit

A3 is complete when input and output run together through the engine; an underrun, overrun,
unplug, replug, default-device change or stream error is visible and recoverable without the
callback reopening a device or leaking a stream; the callback and conversion path is under the
allocation guard with saturation and a long run; the clock rule is implemented and measured;
the first hardware rows per platform pass the protocol and include a 24-hour soak; a rate
mismatch is a named adapter decision rather than an implicit error; and no bit-perfect,
exclusive-mode or measured-latency claim exceeds what the rows show.

## 10. A3 solutions and device runbook

### Solution summary

| Slice | Solution in the tree | Evidence | Remaining |
| --- | --- | --- | --- |
| A3.1 capture and clock | `Duplex`, typed `DuplexRequest`, `ClockRelation::Unmeasured`, bounded SPSC input ring (default four prepared blocks), per-stream `InputTiming`/`OutputTiming`, input overrun/underrun counters | Ring/overrun/underrun/all-format tests, full-duplex render and partition invariance at 44.1/48/96 kHz under the guard | Input callback on a real device (A3.5) |
| A3.2 identity and recovery | `DeviceSelection::{Default, Name, Id}`, `DeviceInfo` identity/metadata, `input_devices`, identity-first default match with visible name fallback, `StreamError` classification, `OutputStatus::last_error`/`recovery_needed`, control-side `Output::restart`/`Duplex::restart`/`Capture::restart` | Identity/metadata/classification/recovery-advice tests; real device list probe | Real unplug/replug/default-change rows and stream-release check |
| A3.3 measured latency | `measure_round_trip`, `LatencyReport` with upper-median round trip, recorded external path, device path, spread, capture count and supplied clock relation | Known delays at 44.1/48/96 kHz, multi-capture median/spread, every refusal | Hardware loopback row with a named instrument and external path |
| A3.4 guard and stress | Callback render body, saturated event queue, saturated input ring, 2,000-callback output and full-duplex runs, every handled input/output format, optional cpal callback wrapper under `alloc-guard` | Allocation-guard tests; 3-second guarded real output smoke: 302 callbacks, zero errors/drops, no allocation abort | Real input callback and long device run |
| A3.5 capture and soak harness | `Capture` with bounded interleaved recording ring and control-side `read`/`pending`, `input_devices`, `examples/loopback.rs`, `examples/soak.rs`, `alloc-guard` feature | Capture drain/refusal tests; both examples compile; output smoke recorded | Recorded platform rows and 24-hour soak |

### Device runbook

1. **Check the tree and endpoints.**

   ```text
   cargo xtask ci
   cargo run -p vn-audio-io --example devices
   ```

   Record the output and input endpoints, their identities and drivers. A host with no input
   endpoint cannot run a loopback or capture row; that is **not run**, not a pass.

2. **Build the instrumented guard and run a short output smoke.**

   ```text
   VN_AUDIO_OUTPUT="<output display name>" \
   VN_AUDIO_SOAK_SECONDS=10 VN_AUDIO_SOAK_INTERVAL=1 \
   cargo run -p vn-audio-io --example soak --features alloc-guard
   ```

   The example installs `assert_no_alloc::AllocDisabler`; an allocation on the cpal callback
   thread aborts the process. It reports callbacks, frames, peak, errors, dropped events and
   clipped samples. It also prints a changing `stream error` and calls `Output::restart` on a
   recoverable error, which is the lifecycle observation path.

3. **Route a loopback and measure the round trip.**

   Connect the output to an input (cable or interface loopback), set the input/output names and
   the external path length recorded with the instrument, then run:

   ```text
   VN_AUDIO_OUTPUT="<output display name>" \
   VN_AUDIO_INPUT="<input display name>" \
   VN_AUDIO_EXTERNAL_PATH=<external frames> \
   cargo run -p vn-audio-io --example loopback --features alloc-guard
   ```

   The example plays a deterministic noise burst through `Output`, records through `Capture`,
   and feeds the pair to `measure_round_trip`. It prints the capture/output formats, capture
   overrun/underrun counters and the round-trip/external/device/spread report. A `None` report
   means the capture did not correlate; treat it as inconclusive, not zero latency.

4. **Run the long soak.**

   ```text
   VN_AUDIO_OUTPUT="<output display name>" \
   VN_AUDIO_SOAK_SECONDS=86400 VN_AUDIO_SOAK_INTERVAL=60 \
   cargo run -p vn-audio-io --example soak --release --features alloc-guard
   ```

   Keep the graph and scheduled pattern running for 24 hours; record counters at intervals and
   process memory or an equivalent stable measure. A shorter run is inconclusive, not a short
   soak pass.

5. **Record the row.** Fill every field in
   [`AUDIO-DEVICE-PROTOCOL.md`](AUDIO-DEVICE-PROTOCOL.md) §2: build, host, backend, endpoint
   identity, requested/negotiated format and buffer, graph, test stage, load, duration,
   counters, capture/loopback record, priority, result and notes. Do not mark a row pass from a
   build, an application meter or a buffer size alone.

### Current gaps

The development host listed two output endpoints and no input endpoint. The guarded output
smoke passed, but no input/loopback row, real-device lifecycle row, measured-latency row or
24-hour soak exists yet. No hardware row is claimed.
