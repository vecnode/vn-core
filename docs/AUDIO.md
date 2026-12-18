# Audio

The audio foundation is six MIT-licensed crates under `crates/`, plus the Audio page of the
reference application. This page is the current contract: what the engine guarantees, what
the adapters do, and what is deliberately out of scope.

- The synthesizer nodes and the 32-voice voice graph are described in
  [`AUDIO-SYNTH.md`](AUDIO-SYNTH.md); the proposed live modulation-routing contract is in
  [`AUDIO-ROUTING.md`](AUDIO-ROUTING.md).
- The Audio page, its Synth surface (with the Signal test bench and Analysis views reached from Info), its WAV export and its mockup are described in [`AUDIO-UI.md`](AUDIO-UI.md).
- Timing, targets and the offline driver are specified in
  [`AUDIO-CONTROL.md`](AUDIO-CONTROL.md).
- The conformance harness and measurement baseline are in
  [`AUDIO-CONFORMANCE.md`](AUDIO-CONFORMANCE.md); a real-device run is made with
  [`AUDIO-DEVICE-PROTOCOL.md`](AUDIO-DEVICE-PROTOCOL.md).

## 1. Crates and licences

| Crate | Licence | Contract |
| --- | --- | --- |
| `vn-audio` | MIT | The real-time engine and synth core: blocks, prepared graphs, processors, parameters, the voice allocator, oscillators, LFOs, envelopes, filters, modulation, effects, patterns and offline rendering. No I/O, no clock and no `unsafe`. |
| `vn-audio-analysis` | MIT | Fixed-window spectrum analysis for the control side. No I/O and no FFT in the engine. |
| `vn-audio-file` | MIT | Bounded WAV and optional FLAC codecs and the file/live adapters that move blocks through the engine. |
| `vn-audio-rate` | MIT | Explicit streaming sample-rate conversion with a latency report. |
| `vn-audio-session` | MIT | File + rate + engine + device playback composition and latency aggregation. |
| `vn-audio-io` | MIT | The cpal output, capture and duplex layer, the prepared-engine callback and the bounded output tap. It is the only crate that opens an audio device. |

The rest of the workspace is AGPL-3.0-only. The MIT exception exists so the engine can be
reused without the application licence; the reasoning and limits are in the audit notes below
and in [`NOTICE`](../NOTICE). Dependencies stay explicit: `vn-audio` has no dependency on
another workspace crate, no `unsafe`, and no access to files, processes, sockets or sleeping
threads.

## 2. The engine contract

- **Blocks and prepared graphs.** A plan is compiled and prepared before the stream starts:
  processors, scratch buffers, key layout, parameter map, latency and tail declarations are
  fixed at build. `Engine::process` renders blocks; an install replaces the plan at a block
  boundary with a cut or a fade, and state retention is explicit.
- **Absolute time.** A `ScheduledEvent` names an absolute render frame and is retained by the
  engine until its block. An immediate target write is the other control kind: it changes the
  current value without a schedule entry. A future scheduled event can still override a final
  target at its own frame by design. A processor can also generate events for later nodes in
  the same block (`Processor::drain_generated_events`), which the audio-rate arpeggiator uses
  to start and release notes at sample-exact frames; the plan bounds and counts them.
- **No allocator, lock or wait on the render path.** `Engine::process`, the target path, the
  event schedule, the device callback's queue drain and a plan install are covered by
  `assert_no_alloc` tests. A processor that can allocate or block belongs on the control side.
- **One render rule for live and offline.** `Engine::render_offline` drives the same prepared
  graph, schedule and target rules from caller-owned planar buffers. Its block scratch is
  allocated once; direct, split and offline renders are compared sample for sample.
- **Stable identity.** `NodeKey` is the control-side address that survives a compiled-slot
  move; `NodeId` is the processor-facing address an event uses. The compiled parameter map is
  sorted by key and refuses duplicate keys.
- **Self-describing parameters.** Every reference node declares its names, units, ranges,
  defaults, precision and choice labels in `vn-audio`. The Audio page builds its editors from
  those descriptors rather than duplicating the ranges. The same map drives target readback.
- **Readback.** A control-side caller can read the parameter value of a node through the
  compiled plan. `ModulationReadback` publishes lock-free per-voice source values; the render
  path writes fixed atomic slots once per block and never waits for the UI.
- **Reset.** `Engine::reset` rewinds the frame counter, clears the pending schedule and calls
  `Processor::reset` on every node. It keeps parameter targets, which are settings rather than
  DSP history, and keeps cumulative drop counters.

## 3. Signal path in the reference application

The Audio page opens on **Synth**. The Info panel reopens the Signal & mixer test bench and
the Analysis view, and each of those views carries a **← Synth** button back to the instrument.

- **Synth** is the 32-voice polyphonic instrument. The keyboard and MIDI input drive a
  `VoiceAllocator`; two shared mono LFOs, one per-voice LFO, three envelopes and a route-based
  modulation matrix (up to 32 voice routes) feed each voice. Each voice has a two-oscillator
  `OscStack`, a sub oscillator, noise, feedback, a filter with 12/24 dB pass and shelf
  responses, and the shared master tail: distortion, delay, reverb, formant and stutter. An
  idle voice's oscillator, filter, gain, channel strip, matrix, per-voice LFO and follower
  envelopes write silence and absorb parameter events without running their DSP until the next
  gate; the voice signal and amplitude envelope stay awake to detect that gate. The step
  sequencer is a route source; the arpeggiator schedules held notes through the allocator.
  The page also carries a version-3 patch document with a route list, an embedded factory bank
  of original patches, a local user bank, a playable keyboard with a Hold latch, MIDI/MPE input
  routing and a selected-voice envelope trace. The full inventory is in
  [`AUDIO-SYNTH.md`](AUDIO-SYNTH.md) and
  [`AUDIO-UI.md`](AUDIO-UI.md).
- **Signal & mixer** (reached from Info) is the older two-voice test signal: each voice has a source, an ADSR
  envelope, gain and pan; a mixer, master gain, DC blocker and filter follow. A source can change
  between ten shapes — including filtered white, pink and brown noise, DC, impulses and a
  logarithmic sweep — while sounding, through a short crossfade. Its stereo meter shows
  per-channel peaks, a decaying peak hold and a latched clip count; the hold and the latch stay
  on the control side.
- **Analysis** (reached from Info) reads the bounded output tap and draws a spectrum with selectable L/R channel,
  window length and smoothing. A missing output reads as closed instead of showing zero. The
  page also states the sample rate, block size and engine state, and its diagnostics count output
  callbacks that arrive beyond the previous block's duration.

The Synth tab installs its prepared plan at a block boundary. If the older Signal or Analysis
view is selected programmatically (for its tests), it keeps its existing plan-selection rule.

## 4. Files, rates and devices

- **Files.** `vn-audio-file` keeps WAV reading and writing bounded: malformed and truncated
  input is refused, and the live file ring carries blocks through the engine without making
  the callback read a file. FLAC is behind the crate's feature and keeps the same bounded
  contract.
- **Rate conversion.** `vn-audio-rate` converts blocks explicitly, with named latency/quality
  profiles and a report of the delay it introduces. The engine never silently resamples.
- **Session composition.** `vn-audio-session` joins a file source, an optional rate adapter,
  the engine and an output device, and aggregates the latency of the composition.
- **Devices.** `vn-audio-io` opens cpal output, capture and duplex streams, prepares the engine
  for the negotiated sample rate and maximum block, and exposes a bounded output tap. Callback
  errors are counted for the control side; recovery is a control-side rebuild, not error
  handling in the callback. A stream that cannot open at a requested rate says so instead of
  resampling.
- **MIDI.** `vn-audio` parses MIDI 1.0 bytes into messages with channels preserved. The
  reference application lists the machine's MIDI inputs and opens the selected port on its
  worker through `midir`; the callback forwards raw bytes and the frame parses them, so no MIDI
  parsing runs in the audio callback.

## 5. Tests and evidence

The tests measure behaviour, not only types: block and plan rendering, event ordering at
block boundaries, the target rail, parameter descriptors, offline/direct/split equality,
allocation-free render paths, voice allocation and note stealing, oscillator harmonics and
aliasing, filter responses at 44.1, 48 and 96 kHz, envelope timing, modulation sources and
matrix depths, the five effects, step/arp patterns, MIDI parsing and patch round-trips. The
reference application's Audio page tests render its tabs headlessly, drive the Synth
controls, switch plans and load patches.

The full inventory is in [`TESTS.md`](TESTS.md); the contract check map and the current
measurement baseline are in [`AUDIO-CONFORMANCE.md`](AUDIO-CONFORMANCE.md). A hardware MIDI
capture and the 24-hour device soak are not part of the automated suite; they require a
recorded device run per [`AUDIO-DEVICE-PROTOCOL.md`](AUDIO-DEVICE-PROTOCOL.md).

## 6. Limits and non-goals

The complete Helm port gap register, including the measured DSP deltas and the product gaps
that are deferred rather than fixed, is [`AUDIO-HELM-GAPS.md`](AUDIO-HELM-GAPS.md).

- **No plugin host.** VST/AU/LV2/CLAP hosting is deferred by product decision. There is no host
  adapter, and the reference application does not promise plugin state round-trips.
- **Arpeggiator audio-rate, LFO/step sync not yet.** The step sequencer and the new
  `ArpeggiatorNode` run at sample rate in the prepared graph, so a stalled UI cannot delay an
  arpeggiator note. The LFO and step-sequencer rhythm/retrigger conversions still schedule
  resets on the control side.
- **The modulation matrix route set is fixed for a prepared plan.** R1/R2 support up to 32 voice
  routes and R3 up to 16 shared routes from the source/target catalogue; depth is live, and
  changing a route shape installs a new plan. R2 targets cover oscillator pitch/levels/shape/
  feedback, filter resonance/blend/drive/keytrack/envelope depth and per-voice LFO rate/depth.
  R3 adds the shared matrix, the shared performance source and the shared LFO, effect and
  master gain targets (mono sources only). R4a adds the amplitude envelope as a poly route
  source at its control level, with its own time targets refused while it is a source. The Helm
  reference evidence is recorded in [`AUDIO-HELM.md`](AUDIO-HELM.md); the current contract and
  work order are in [`AUDIO-ROUTING.md`](AUDIO-ROUTING.md).
- **Per-voice analysis is bounded.** The Voice · Analysis card traces amplitude, filter and
  modulation envelopes and the poly-LFO at UI-frame rate from the readback, and draws a
  decimated waveform ring (128 points, every 8th sample) per voice. It is a short recent
  window, not a per-sample capture.
- **Formant has a four-band tuner and an X/Y pad.** Per-band tune, resonance and level offsets
  are applied on top of the morphed vowel; the tuner offsets have no matrix targets of their
  own (X/Y remain the routed pair).
- **Effects are a master tail.** The chain sits after the voice sum and the DC blocker; it is
  not a per-voice formant/stutter placement. The algorithms are this crate's own, not
  byte-identical copies of another synthesizer.
- **MIDI covers MIDI 1.0 notes, pressure, controllers, pitch bend, typed RPN data entry and
  MPE zones/timbre in the application.** RPN 0 sets one global bend range, RPN 6 sets session
  zone member counts and CC 74 is a separate timbre source; per-member bend ranges and
  patch-persisted zone configuration are not implemented.
- **No network in the audio path.** None of the audio crates opens a socket; `vn-net` is a
  separate crate for the parts of the suite that need HTTP.

## 7. Dependencies and release surface

The audio crates compile on Windows, macOS and Linux. The device backend is cpal's FFI, kept
behind `vn-audio-io`; `unsafe` is forbidden in every workspace crate. Linux builds need the
ALSA development headers for the baseline cpal backend; ASIO is not part of the default build.
The crate tree and licences are listed in [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md).
