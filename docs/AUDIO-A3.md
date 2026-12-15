# Audio A3 — device truth

**Status (2026-12-15).** In progress. The platform-neutral A3.4 allocation-guard slice is
delivered and the cpal capability audit is recorded in
[`AUDIO-PLATFORM.md`](AUDIO-PLATFORM.md) §8. **A3.1 capture and clock is the next slice**;
A3.2 identity, default change and recovery, A3.3 measured latency and A3.5 hardware rows and
soak follow. Section 3 lists the A3.0 decisions to confirm before the public adapter types
change. This page is the contract for that phase and the order in which it is earned. The
platform order is in [`AUDIO-PLATFORM.md`](AUDIO-PLATFORM.md); the device procedure and evidence
rules are in [`AUDIO-DEVICE-PROTOCOL.md`](AUDIO-DEVICE-PROTOCOL.md).

A0–A2 delivered a pure engine with a sample clock, a lossless target rail, a retained schedule,
stable node identity, a replaceable graph plan and compiled latency and tails. A3 is the first
phase that makes claims about a real device. The engine stays OS-neutral: `vn-audio` has no
device, thread, clock or platform API, and `vn-audio-io` is the only crate that opens a device.
A platform claim is a set of recorded hardware rows, not a build result.

## 1. Where the device layer is at the start of A3

The tree has one cpal-backed output path:

- [`output.rs`](../crates/vn-audio-io/src/output.rs) starts an output stream, mixes the engine
  in sub-blocks, converts planar `f64` to the negotiated interleaved format, and publishes
  peaks, callbacks, frames, errors, dropped events, installed/rejected plans, graph latency and
  tail through `OutputStatus`.
- [`targets.rs`](../crates/vn-audio-io/src/targets.rs) owns the fixed stable-key target table;
  the callback never locks it.
- The callback render body is allocation-guarded, including through the A2 plan
  install/return path and the A3.4 saturated-queue, long-run and every-format tests.
- The output path is output-only and exact-rate. An engine with input channels is refused
  before a device is opened. Device errors are counted but not classified or healed. Devices
  are selected by display name, which is not guaranteed unique. There is no capture, no
  full-duplex path, no device timestamp observation, no stable device identity, no recovery
  and no measured round-trip latency.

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

## 3. A3.0 decisions to record before the public types change

These are the decisions the cpal audit leaves open. The directions below are the proposed
baseline, not yet a delivered contract; record the chosen direction before A3.1 changes an
adapter API.

### A3.1 questions to confirm

1. **Topology:** do we use two cpal streams on the selected device, with the input callback
   pushing into a fixed-capacity SPSC sample ring and the output callback owning the engine?
   Recommended: yes.
2. **Clock:** is the output callback's frame clock the engine timeline, with input and output
   timestamps recorded separately and no cross-stream subtraction unless a backend-specific
   shared origin is verified? Recommended: yes.
3. **Overload:** does an input overrun drop the newest frame and count it, and does an output
   underrun zero-fill the missing block and count it? Recommended: yes.
4. **Ring capacity:** is capacity chosen by the caller at start, with a default of four prepared
   blocks (at least one block), rather than a fixed global constant? Recommended: yes.
5. **Public surface:** do we add a dedicated full-duplex entry point for an engine with input
   and output channels, keep `Output` output-only, and defer a capture-only public type until a
   consumer needs it? Recommended: yes.
6. **Input/rate shape:** must input channels match the engine's input channels and the input
   and output configs match the engine sample rate before any device opens? Recommended: yes.
7. **Timestamps now, latency claim later:** do we expose per-stream timestamp observations and
   overload counters in A3.1, while withholding a measured-latency claim until A3.3? Recommended:
   yes.

The table below keeps the recommended direction and the reason each decision is needed; A3.2
and A3.3 repeat this question pass for identity/recovery and measured latency.

| Decision | Proposed direction | Why it cannot be assumed |
| --- | --- | --- |
| Full-duplex topology | Two cpal streams on the selected device: the input callback converts and pushes into a fixed-capacity SPSC sample ring; the output callback pulls, zero-fills a missing block and counts it; the output callback owns the engine. | cpal exposes no combined duplex stream. The two callbacks are separate threads and may drift; the ring and its counters make the handoff explicit. |
| Device clock | The engine timeline is the output callback's frame clock. The output `playback` instant is the device-side boundary reference; the input `capture` instant is recorded beside it. Never subtract one stream's `StreamInstant` from another unless a backend-specific shared origin has been verified and recorded. | cpal documents that stream clock origins may differ, and some hosts start each stream at zero. A sample-order ring gives alignment relative to callback processing, not a physical capture-to-playback offset. |
| Capture buffering and overload | Fixed capacity chosen at start from frames per channel and channel count. Input drops the newest frame on overrun and counts it; output zero-fills a short block and counts the underrun. No allocation, no spin, no catch-up loop. | A growing buffer hides a missed deadline and moves latency unpredictably. The adapter must state what a missed block sounds and counts as. |
| Device identity and selection | Expose the backend `DeviceId` string when available beside the display name, and select by identity first. A name is a fallback only when the backend has no identity, and is reported as such. | Display names are not unique and can change. The current `Request::device: Option<String>` cannot express the difference. |
| Default change and recovery | The stream error callback classifies `DeviceChanged`, `DeviceNotAvailable` and other errors into status; the control side observes the typed reason, stops the old stream and rebuilds. The callback never reopens a device. A default-device change is followed only by a control-side decision. | Recovery in the callback would allocate and block, and cpal's host paths do not behave identically. The adapter must hand the decision back to the owner. |
| Rate boundary | The input and output configs must match the engine and each other; a mismatch is a typed refusal. Conversion remains A4. | An implicit resampler would hide quality and latency behind the device adapter. |
| Latency claim | Report engine declared latency, negotiated buffer and per-stream timestamp observations separately. A measured round trip comes only from the hardware latency stage with the external path recorded. | A buffer size or a timestamp difference is not a measured round trip. |
| Hardware matrix | Use the first row per platform in [`AUDIO-PLATFORM.md`](AUDIO-PLATFORM.md) §3 and the stages in [`AUDIO-DEVICE-PROTOCOL.md`](AUDIO-DEVICE-PROTOCOL.md); no platform is claimed until its row passes. | CI compilation and platform-neutral tests are not device evidence. |

## 4. Slices

### A3.1 — capture and clock

Add a capture path that converts the device's interleaved input to planar `f64` through a
fixed-capacity ring, and a full-duplex path that feeds an engine with external input channels
from it. The output callback remains the render owner. Record input and output callback
timestamps and compute per-stream durations; expose the observations and the overload counters.
A missing input block is silence with an underrun count; an overrun drops the newest input with
an overrun count. The callback path stays allocation-free and lock-free.

**Tests.** Input conversion for every handled sample format under the allocation guard; ring
push/pop under the guard; a full ring drops and counts; an empty ring zero-fills and counts;
full duplex renders known input through the engine with block-size invariance at 44.1, 48 and
96 kHz; a capture-only engine and a full-duplex engine have typed shape refusals before any
device opens. The real device is exercised only in A3.5.

**Exit.** Input and output run together through the engine; an underrun or overrun is visible,
counted and does not allocate, block or panic; the clock rule in section 3 is implemented and
tested at the ring and callback level; the engine remains single-rate.

### A3.2 — identity, default change and recovery

Expose stable device identity and structured description where cpal provides them, select by
identity, and make the fallback explicit. Classify stream errors by `ErrorKind` and expose a
typed reason to the control side. Add a control-side recovery procedure that stops the old
stream and opens a new one, without the callback touching a device. A default-device change is
observed and reported; the owner decides whether to follow it.

**Tests.** Identity formatting and selection fallback at the pure-data layer; error
classification and status counters; a simulated error causes the control-side restart path to
stop and replace rather than reopen in the callback; stream-release checks; no lock or
allocation on the audio side. The real unplug/replug and default-change cases are hardware rows.

**Exit.** A lost, changed or failed stream is visible and recoverable without the callback
reopening a device or leaking a stream; an application can select a device by identity and can
fall back visibly when the backend does not expose one.

### A3.3 — measured latency

Add the timestamp observations and the external-loopback measurement procedure: play an
impulse or correlated signal, capture it on the input path, subtract the recorded external path
and report the device path at each supported buffer and rate. Keep the engine's declared
latency, the adapter's buffer observation and the measured round trip as separate numbers.
Report spread, not one sample.

**Tests.** Timestamp arithmetic within one stream; the clock rule's refusal to subtract
unrelated streams without a recorded calibration; the protocol's latency stage with real
hardware. A buffer size alone never passes this slice.

**Exit.** The device path is measured with a named external loopback and recorded; the report
states the clock relation and the spread; no claim of measured latency exists from a buffer size
alone.

### A3.4 — allocation guard, saturation and stress

The first slice is delivered: the callback render body is under `assert_no_alloc` for a
saturated 256-event queue over a 2,000-callback run and every handled output sample format.
The remaining work is the capture-side guard, queue saturation at the input ring, a long device
callback run and the cpal closure itself as far as it can be exercised without a device.

**Tests.** Existing callback, target, schedule, conversion and plan-install tests stay green;
input push/pop and full/empty ring paths join the guard; the gate keeps no wall-clock threshold.

**Exit.** The complete callback and conversion path is guarded, saturation and a long run are
explicit cases, and the boundary that still needs a real device is named rather than implied.

### A3.5 — first hardware rows and soak

Record the first conservative row per platform as defined in
[`AUDIO-PLATFORM.md`](AUDIO-PLATFORM.md) §3: Windows WASAPI shared, macOS CoreAudio, and Linux
ALSA, at the stated rate, channel count and buffer. Run the device protocol stages: smoke,
signal, events and controls, lifecycle, latency and soak. Run one 24-hour soak per
platform/backend combination.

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

## 6. Implementation order

1. **A3.0 decisions — proposed in section 3.** Confirm the full-duplex topology, clock rule,
   overload policy, identity selection, recovery ownership, rate boundary, latency claim and
   hardware matrix before the first public adapter type changes.
2. **A3.1 capture and clock.** The input conversion, bounded ring, full-duplex callback and
   timestamp observation.
3. **A3.2 identity and recovery.** Device identity, typed error observation and the control-side
   restart procedure.
4. **A3.3 measured latency.** The per-stream observations and loopback measurement procedure.
5. **A3.4 guard and stress — first slice delivered.** Extend the guard to the capture ring and
   the remaining saturation cases.
6. **A3.5 hardware rows and soak.** Earn the first per-platform rows and the 24-hour record.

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
