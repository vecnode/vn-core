# Audio device test protocol

**Status (2026-12-15).** Current through A2 delivery, A3.1 capture and clock, A3.2 identity
and recovery, the A3.3 measurement core, the A3.4 guard/stress close and the A3.5 capture
recording surface; **the recorded hardware rows and the 24-hour soak remain**. This page
defines how a device run is made and recorded. It claims no device support by existing: a
support claim is a set of completed rows. The current tree has no completed row; the one
earlier hardware observation is recorded at the end and does not satisfy this protocol.

The engine checks live in [`AUDIO-CONFORMANCE.md`](AUDIO-CONFORMANCE.md). The platform order
and cpal audit are in [`AUDIO-PLATFORM.md`](AUDIO-PLATFORM.md), and the A3 contract, decisions
and slices are in [`AUDIO-A3.md`](AUDIO-A3.md). This protocol is for the part a test suite
cannot exercise: a real device, driver, clock and operating system.

## 1. What a device record must establish

A record says which build, on which machine and device, produced which signal for how long, and
which numbers changed. It must make four things checkable:

1. the stream opened at a stated rate, channel count, sample format and buffer size, and produced
   the expected signal without unexpected errors;
2. control changes reached the engine at a defined time and did not corrupt the stream;
3. a stream can be stopped, closed, lost and opened again without a leak or a crash;
4. the record makes no claim beyond what was measured.

A green unit test, a build that links, or "it sounded fine" is not a device record. A capture or
loopback is the instrument when the question is signal correctness; the application's peak
meter is a diagnostic display, not a calibrated measurement.

## 2. Required record fields

| Field | Required content |
| --- | --- |
| Date and build | Date, commit or release tag, and whether the tree was clean. |
| Host | OS name and build, architecture, CPU and power plan or equivalent. |
| Backend | The host API and mode: WASAPI shared, CoreAudio, ALSA, and any later opt-in backend. |
| Device identity | Name from the backend, driver or firmware string when available, and the selected endpoint. A display name alone is not proof of a stable identity. |
| Negotiated format | Sample rate, output channel count, sample format and actual buffer frames. Put requested and negotiated values side by side. |
| Graph | The engine graph and the parameter values used. Name the fixture or link the exact code. |
| Test | Which stage below was run: smoke, signal, events, lifecycle, latency or soak. |
| Load | Other audio applications closed or reported; CPU load when the run was made. |
| Duration | Wall time, frames and callbacks. For a soak, the configured length. |
| Counters | Device errors, dropped events, callbacks and frames. Report the value at the start and end. |
| Audio record | The capture or loopback file when signal correctness is claimed, with the reference level and analysis. "No capture" is a valid entry and limits the claim. |
| Priority | Whether the host granted the real-time priority request, or whether the API exposed no answer. |
| Result | Pass, fail or inconclusive, with the reason and the evidence path. |
| Notes | Anything that changes the comparison: converter, headphone amplifier, cable, OS update, another application that held the device. |

## 3. Stages

The stages are cumulative for a claim. A smoke row is still useful evidence; it is not a signal
or soak claim.

### 3.1 Smoke

- Build from the named tree and record the build.
- Open the selected output and leave the signal gates closed. Confirm the stream reports the
  expected device, rate, channels, format and buffer size, and that nothing is audible before a
  signal is requested.
- Run one known signal for at least 60 seconds. Record callbacks, frames, errors, dropped events
  and peak.
- Close the stream while it is running and reopen it. The application must exit cleanly and no
  device endpoint may remain held.

**Pass.** The stream opens, frames advance, a requested signal is produced, closing releases the
device and the application falls back to the stated no-device state without a panic or hang.

### 3.2 Signal

This is the stage that uses an external instrument.

- Route the output to a capture interface, a digital loopback or an S/PDIF input. Set a known
  fixed level and disable system sounds and effects.
- Play a 1 kHz sine at a known gain. Measure frequency, level, DC and channel placement.
- Play a left-only and then a right-only signal and confirm the channel mapping.
- Play the logarithmic sweep and the three noise colours if the run is qualifying those sources.
  Record the analysis source and the method; an FFT or the existing tests' measurement vocabulary
  belongs in the record.
- Stop the signal without closing the stream and confirm silence. Close the stream and confirm
  that the device is released.

**Pass.** The measured frequency, level and channel placement match the source and gain inside a
tolerance stated in the record; the stop is silent; no unexpected clip or error counter moves.
A run that only reports the application meter is **inconclusive** for this stage, not a pass.

### 3.3 Events and controls

- While a test tone plays, move gain, pan, cutoff, Q, filter form and source selection, including
  changes at signal peaks and a rapid sequence of changes.
- Capture the output when possible and look for a discontinuity, a lost final value or a change
  that becomes stuck.
- Record dropped-event counters before and after. A dropped-event counter that moves because a
  queue or callback exceeded its bounded capacity is a failure of the scenario, not noise.

**Pass.** The final control state is audible and measured, the expected change happened at the
scheduled time within the declared resolution, no clip or error counter moved unexpectedly, and
the captured output contains no unexplained discontinuity. A subjective "sounds clean" is a
note; it is not the pass criterion.

The lossless target rail, the absolute scheduled timeline and the public offline driver are
delivered by A1; A2 stable `NodeKey` addressing, the `GraphPlan` install with cut/fade, the
adapter replacement/return queues, stable-key target carry, the click test and compile-time
latency/tail reports are in the tree, while the measured device round trip, capture/recovery
and the hardware rows are still to come. A3's first slice puts the callback render body under
the allocation guard for a saturated queue, a long run and every handled format, but the cpal
closure and a real device callback still need the A3 hardware work. The device stage expects a
scheduled frame to be
honoured within the declared resolution, and records the engine and queue dropped-event
counters around the run. The callback
submits each drained event once; an event for a later callback is retained by the engine, not
dropped at the block boundary.

### 3.4 Lifecycle

Run each case and record which one applies:

- switch the output device or endpoint while the application is open;
- unplug the selected device while the stream is running, then plug it back;
- if a button or command exists, fall back to the default device;
- fail the stream and let the control side recover it.

**Pass.** Stream loss is visible in the counters, the application remains responsive, recovery
uses the control side rather than the audio callback, and the reopened stream reports its new
format. A3.2 provides classified stream errors, a typed selection and the control-side
`restart` operation; these cases still need their hardware rows and remain **not run** until
A3.5, when they become pass/fail rows.

### 3.5 Latency

Latency is not asserted from a buffer size alone. Measure it only with an input path or an
external loopback whose own delay is known and recorded:

- report the engine or adapter's declared latency as a request, the device's reported buffer or
  stream latency, and the external loopback delay;
- play an impulse or correlated signal and measure the round trip;
- subtract the known external path and record the resulting device path;
- repeat at every supported buffer size and sample rate; report spread, not only one sample.

A2 provides the engine's declared path latency, A3.1 provides capture plus separate per-stream
timing observations, and A3.3 provides the correlation measurement core and `LatencyReport`.
A3.5 adds the capture-only recording surface and `examples/loopback.rs`; the recorded row with
a named instrument and external path is still owed, so this stage is **not run**. The report
must name the clock relation as unmeasured unless a shared origin is verified or a calibration
is recorded. The protocol forbids wording that implies a measured latency when only a buffer
size, a declaration or two unrelated stream instants are known.

### 3.6 Soak

- For each claimed platform and backend, run at least one supported rate, channel count and
  buffer size for the stated soak length. The baseline target is 24 hours.
- Keep the same graph and a scheduled parameter pattern running; record counters at intervals.
- Record process memory or an equivalent stable measure. A monotonic growth of the engine's own
  buffers or of the process over the run is a failure to investigate.
- At the end, close and reopen once and verify the device is released.

**Pass.** No crash, hang, unexpected error or dropped event; memory does not rise without a
stated explanation; reopening works. An interrupted run shorter than the stated length is
**inconclusive**, not a short soak pass.

## 4. Matrix and configuration

The protocol does not choose the supported hardware matrix on the author's behalf. Every claimed
platform needs at least one row per relevant configuration:

| Axis | Values to qualify before a broad claim |
| --- | --- |
| OS and backend | Windows WASAPI shared, macOS CoreAudio, Linux ALSA; later opt-in backends are separate rows. |
| Sample rate | 44.1, 48 and 96 kHz; a higher rate only when claimed. |
| Buffer | Requested and actual: 64, 128, 256, 512 and 1024 frames where the host offers them. |
| Channels | Mono and stereo; later layouts are separate claims. |
| Format | The handled formats the platform actually offers, at least the common float and 16/24-bit paths. |
| Device | At least one built-in and one external endpoint per claimed platform, or an explicit statement that only one class was tested. |
| Run | Smoke and a signal capture per row; a 24-hour soak per platform/backend combination. |

A row is unsupported until it passes, and a failed row is recorded rather than removed. A
driver update can invalidate a row; the record names the driver version and date.

## 5. Result rules

- **Pass** — the required stage ran on the recorded build and device, all required checks held,
  and the evidence is attached or linked.
- **Fail** — a required check did not hold, or an expected counter moved without an explanation.
- **Inconclusive** — no instrument, no matching format, an interrupted run, or an environmental
  condition that prevents comparison. Inconclusive is not pass.
- **Not run** — the capability does not exist yet in the tree, or the configuration was not
  exercised. It is recorded so the gap is visible.

A claim of "works on Linux", "bit-perfect", "low latency", "exclusive mode" or "soak-stable" is a
summary of rows, not a property inferred from a build. The CI gate on three operating systems is
compilation and platform-neutral tests; it is not a device record.

## 6. Current evidence

The earlier single-generator slice was exercised by hand through a real S/PDIF endpoint on one
Windows machine:

- 48 kHz, stereo, 2-channel `f32`, a callback buffer reported as 480 frames;
- zero device errors and a peak that matched the gain setting.

That observation validated a device path and the stereo meter for that slice. It is not a row in
this protocol: it did not record the build, driver, exact device identity, signal capture,
lifecycle cases or soak, and it predates the current two-voice chain. It is kept here as history,
not as support evidence.

A 2026-12-15 host probe on the development machine listed two Windows output endpoints and no
input endpoint. It could not run a loopback or capture row; that absence is a host condition, not
a pass.

A 2026-12-15 guarded output smoke ran on the same host's default Windows WASAPI shared S/PDIF
endpoint at 48 kHz stereo `f32` with a reported 480-frame buffer: 3 seconds, 302 callbacks,
145,536 frames, zero errors, zero dropped events, zero restarts and no allocation abort with
the `alloc-guard` feature and `AllocDisabler` installed. It is an instrumented observation, not
a protocol row: there is no capture, no signal analysis, no 24-hour duration and no input path.
