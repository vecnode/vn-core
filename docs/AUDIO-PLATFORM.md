# Audio platform plan — Windows, macOS and Linux

**Status (2026-12-15).** A1 and A2 are delivered on `dev`; A3 is in progress with its
platform-neutral callback allocation-guard/stress slice, A3.1 capture and clock, A3.2 identity
and recovery, the A3.3 measurement core, the A3.5 capture recording surface and the guard/soak
harness delivered. A 3-second guarded real output smoke passed with 302 callbacks. The cpal
capability audit is recorded in section 8. The A3 contract, decisions and slice plan are in
[`AUDIO-A3.md`](AUDIO-A3.md). **The recorded hardware rows and the 24-hour soak are next.** No
platform row below is a current support claim. The device procedure and the evidence rules are
in [`AUDIO-DEVICE-PROTOCOL.md`](AUDIO-DEVICE-PROTOCOL.md).

A platform claim is a set of recorded hardware rows, not a build result. The CI gate on three
operating systems proves compilation and platform-neutral engine tests; it is not a device
record. The historical Windows S/PDIF observation in the protocol remains history, not a row.

## 1. What exists now

The device layer is a cpal-backed output path and a full-duplex path, exact-rate and
baseline-host only:

| OS | Current baseline | Not in the tree |
| --- | --- | --- |
| Windows | WASAPI shared output, full duplex and capture | exclusive mode, recorded hardware rows, measured latency |
| macOS | CoreAudio output, full duplex and capture | aggregate-device handling, recorded hardware rows, measured latency |
| Linux | ALSA output, full duplex and capture | PipeWire/JACK, recorded hardware rows, measured latency |

The engine is OS-neutral. `vn-audio` has no device, thread, clock or platform API; `cpal` stays
behind `vn-audio-io`, and the workspace writes no `unsafe`. A3 must stay in that shape.

## 2. The order after A2

The engine must be able to report latency and install a graph before a device adapter can
measure or host it. The order is therefore:

1. **A2** — stable keys, graph-plan install and retirement, transitions, node latency/tails,
   path-latency compensation and the A2 test matrix. This is platform-neutral and works on the
   current three OS targets.
2. **A3 — device truth.** Capture and full-duplex, callback timestamps as the device clock,
   observable block/xrun state, stable identity, default-device change and recovery, measured
   loopback latency, the callback allocation guard, a hardware row per claimed platform and a
   24-hour soak.
3. **A4** — bounded file decode/encode and the explicit sample-rate adapter. The A4 contract
   and next steps are in [`AUDIO-A4.md`](AUDIO-A4.md).
4. **A5** — MIDI, transport/tempo, automation and the CLAP-first host adapter; VST3 only after
   its licence decision is recorded.
5. **A6** — backend quality: exclusive backends, dither, verified priority and jitter.

A2 does not delay the platform work by accident: the A3 capability audit can start once the A2
contract is frozen, because it does not need a running A2 implementation. No A3 code lands
before A2 is green and tagged in the phase record.

## 3. First rows to earn

The first device evidence should be one conservative row per platform, before any broad claim:

| Platform | Suggested first row | Why this row first |
| --- | --- | --- |
| Windows | WASAPI shared, built-in endpoint, 48 kHz stereo, 256-frame buffer | It is the current baseline path and the least ambiguous Windows row. |
| macOS | CoreAudio, built-in output/input, 48 kHz stereo, default buffer | It tests the native callback and device model without an aggregate device. |
| Linux | ALSA hardware device, 48 kHz stereo, explicit period/buffer | It tests the direct path; PipeWire/JACK is a later adapter row. |

Each row records the machine, OS build, driver, endpoint identity, format, rate, requested and
actual buffer, build, duration, counters and the result under the protocol's five verdicts.
A skipped or inconclusive row stays visible. A broader claim waits for a second device class, a
second rate and a separate row, as the protocol's matrix requires.

## 4. Windows

**Current.** cpal's WASAPI shared-mode output, exact engine rate, sample-format conversion,
output peaks and error counters.

**A3 work.**
- capture and full-duplex with a single device clock;
- stream and device timestamps exposed as observable block boundaries;
- stable endpoint identity and default-device change detection;
- recovery by the control side, never by the callback reopening a device;
- measured loopback latency, not a buffer-size guess;
- the callback and conversion path under the allocation guard, including queue saturation and
  a long run;
- at least one Windows hardware row and a 24-hour soak.

**A6 questions.** WASAPI exclusive mode, higher-rate paths, event-driven low-latency behaviour,
thread priority and formats. cpal's current safe API may not expose every one of these; any
extension stays behind `vn-audio-io` and its FFI stays in a safe dependency. ASIO is a separate
licence and backend decision, not part of the baseline.

## 5. macOS

**Current.** cpal's CoreAudio output, exact engine rate, sample-format conversion, output peaks
and error counters.

**A3 work.**
- capture and full-duplex through the native device callback;
- CoreAudio timestamps as the device-side clock;
- stable device identity (the CoreAudio device UID where the backend exposes it);
- default-device, device-removal and sample-rate-change handling by the control side;
- recovery and measured loopback latency;
- the callback and conversion path under the allocation guard;
- one macOS hardware row and a 24-hour soak.

**A6 questions.** Aggregate devices, channel layouts, device sample-rate changes, multi-device
graphs and real-time thread priority. The baseline row uses the built-in device; aggregate and
multi-device behaviour need their own rows.

## 6. Linux

**Current.** cpal's ALSA output, exact engine rate, sample-format conversion, output peaks and
error counters.

**A3 work.**
- capture and full-duplex on a hardware ALSA device;
- period and buffer behaviour, xrun observation and recovery on the control side;
- stable device identity and default-device change;
- measured loopback latency;
- the callback and conversion path under the allocation guard;
- one ALSA hardware row and a 24-hour soak.

**A6 questions.** PipeWire and JACK as separate opt-in adapters, real-time scheduling policy
(audio group, RTKit or an explicit host arrangement), device naming, server graph and xrun
behaviour. The engine does not call for a priority or install a server; those are adapter and
operator decisions with a visible result.

## 7. The next concrete work

1. A2 is delivered; its contract, decisions and evidence are in
   [`AUDIO-A2.md`](AUDIO-A2.md) and [`AUDIO-CONFORMANCE.md`](AUDIO-CONFORMANCE.md).
2. The **A3 capability audit** of cpal 0.18.2 is recorded in section 8. It adds no backend and
   no dependency. The A3 contract, decisions and slice plan are in
   [`AUDIO-A3.md`](AUDIO-A3.md).
3. A3.1 capture and clock; A3.2 identity, default change and recovery; A3.3 measured latency;
   A3.4 the allocation guard, callback saturation and stress; A3.5 the first hardware rows and
   soak. The first three can be reviewed independently, but no platform is claimed until its
   row passes. A3.1 is delivered: `Duplex` pairs an input and output stream over a bounded ring
   with overrun/underrun counters and separate per-stream timestamp observations. A3.2 is
   delivered: typed selection by stable identity, structured device metadata, classified stream
   errors and the control-side `restart` procedure. A3.3's measurement core is delivered:
   `measure_round_trip` correlates a known stimulus with captured loopback and reports the
   round trip, external path, device path and spread with the supplied clock relation. The
   A3.4 guard/stress slice is delivered: the callback render body is under the allocation guard
   for a saturated event queue, a saturated input ring, a 2,000-callback run (including a
   full-duplex run) and every handled input/output format. A3.5's capture-only recording
   surface, input-device listing, loopback example, optional `alloc-guard` callback wrapper
   and `soak` harness are delivered; a 3-second guarded real output smoke passed with 302
   callbacks and no allocation abort. **The recorded hardware rows and the 24-hour soak are
   next**; the real input callback and the recorded rows remain. A probe of the development
   host on 2026-12-15 listed two Windows output endpoints and no input endpoint, so it could
   not produce a loopback row.
4. A4 content/rate adapters are delivered in `vn-audio-file` and `vn-audio-rate`; next is A5
   musical time and host work, with A6 backend quality after that. The A4 record is in
   [`AUDIO-A4.md`](AUDIO-A4.md).

The target is a Rust platform that is honest at every edge: the pure engine stays pure, the
adapter owns the OS, the hardware record owns the claim, and the next phase is chosen on
evidence rather than on the existence of a wrapper.

## 8. cpal 0.18.2 capability audit (2026-12-15)

This audit reads the cpal 0.18.2 API the adapter already depends on; it adds no backend and no
dependency. It answers what the current stack can and cannot expose before A3.1–A3.5 are
designed.

| Question | What cpal 0.18.2 exposes | What the adapter still has to decide or build |
| --- | --- | --- |
| Capture | `DeviceTrait::build_input_stream<T, D, E>` with an input data callback and an error callback, on the same device abstraction. | A capture path in `vn-audio-io`, input format conversion, bounded buffering and its overload counters. |
| Full duplex | Input and output are separate `Stream` values; there is no combined duplex constructor. | Whether to run two streams on one device, how to connect them, and how a missing or late input block is represented. |
| One device clock | Both callback infos carry timestamps (`InputStreamTimestamp` has `callback` and `capture`; `OutputStreamTimestamp` has `callback` and `playback`). cpal documents that `StreamInstant` origins are not guaranteed shared across streams, and some hosts start each stream at zero. | A clock decision that does not subtract two unrelated stream clocks: a shared backend path, FIFO sample ordering with measured offset, or an explicit calibration. This is an open A3 decision. |
| Block and xrun observation | The data callback receives the callback/capture or playback instants and the device buffer length; the error callback receives the host error. | Per-stream block-boundary and xrun counters, with the observation window named. A cross-stream offset still depends on the clock decision. |
| Device identity | `DeviceTrait::id()` returns a `DeviceId` (host id plus a device-specific string) that implements `Display` and `FromStr`; `description()` exposes name, manufacturer, driver, type, interface, direction and address where the backend provides them; `supports_input`/`supports_output` report direction. | Exposing the stable id beside the display name, selecting by id rather than a non-unique name, and keeping the fallback when a backend returns no id. |
| Default-device change | There is no host-wide device-change subscription in the trait. cpal's stream error callback can report `ErrorKind::DeviceChanged`, and unplugged devices surface `DeviceNotAvailable`; the WASAPI, CoreAudio and PipeWire paths carry those paths. | A typed error observation in the adapter, and control-side recovery that stops and rebuilds instead of reopening from the callback. |
| Stream errors and recovery | The error callback receives `cpal::Error`; the stream has `play`, `pause` and `buffer_size`; build calls accept a timeout. | A control-side recovery policy, stream replacement and leak checks. The callback only records; the adapter does not reopen a device there. |
| Sample rate and format | Supported config ranges, exact-rate selection with `try_with_sample_rate`, fixed or default buffer size, stream sample format and `stream.buffer_size()`. The explicit adapter now lives in `vn-audio-rate` (A4). | Device-level composition of the rate adapter with a stream and any buffer-size negotiation policy beyond the current exact-rate path. |
| Latency | Callback timestamps give capture and playback instants per stream; no measured round trip exists. | The external loopback row and the clock decision; the engine's declared latency is not a device measurement. |
| Exclusive and quality backends | Not part of this baseline; later backend work stays outside the current dependency. | A6 decisions, with their own licence, build and hardware cost. |

The audit's first consequence is that two separate cpal streams do not by themselves provide
one device clock. Any A3 full-duplex implementation must state how it orders and correlates the
two streams; subtracting their `StreamInstant` values is not a portable answer. The second is
that stable identity and typed error observation are available now, while measured latency still
needs both the capture path and a hardware record.
