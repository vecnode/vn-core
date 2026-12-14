# Audio

Status: **engine, one output path, one reference Audio screen.** This page is the contract for
the audio work and the honest list of what is still a gap. Music applications are not a domain
of `vn-core`; the engine and the device layer are reusable parts, and the reference
application's Audio screen is their first consumer.

The design decision behind everything here:

> The engine is the product; a device API, a file format and a plugin format are adapters
> around it.

A future CLAP or VST3 wrapper should be a thin adapter around the same `Processor` and graph.
Nothing in `vn-audio` knows what a device, a thread, a file or a plugin is.

## Crates and licence

| Crate | Licence | What it owns |
| --- | --- | --- |
| [`vn-audio`](../crates/vn-audio/src/lib.rs) | **MIT** | Planar blocks, the `Processor` contract, the compiled graph, sample-offset parameter events, engine-owned parameter descriptors, and the reference nodes `Signal`, `Envelope`, `ChannelStrip`, `Mixer`, `DcBlocker` and `Filter` (plus the smaller `Gain` and `Sine`). `Signal` covers sine, triangle, square, sawtooth, three deterministic noise colors, DC, impulse and a logarithmic sweep. No I/O, threads, clocks, files, sockets or `unsafe`. |
| [`vn-audio-io`](../crates/vn-audio-io/src/lib.rs) | **MIT** | cpal output streams, output-device enumeration, sample-format conversion, a lock-free event queue, left/right peak, clip, error and overflow diagnostics, and the tiny `Output`/`OutputHandle` split. |
| `apps/vn-core-demo` | AGPL-3.0-only | The Audio screen and its worker: two `Signal → Envelope → ChannelStrip` voices into a `Mixer`, `DcBlocker` and `Filter`, metadata-driven controls, the kit-styled device and signal controls, and the live meter. |

The two audio crates are the recorded licence exception to the workspace's AGPL-3.0-only rule:
they carry no application policy and are meant to be reused in other audio software. The
reference application and the rest of the foundation remain AGPL-3.0-only, so a standalone
binary that links the reference application is still AGPL as a whole. Future audio crates are
expected to follow the same MIT rule; a dependency with a copyleft licence needs its own
decision rather than becoming an accidental one.

## Shape

```text
UI (egui) ── actions / OutputHandle.send_event ──┐
                                                ▼
                             worker: builds Engine, owns Output (cpal Stream)
                                                │ engine moved into the callback
                                                ▼
                              vn-audio-io render callback (no allocation)
                                                │
                                                ▼
                              vn-audio: prepared graph, blocks, events
```

- **`vn-audio` is pure.** The graph and every node are built on a control thread. `Engine::build`
  calls `Processor::prepare` once, which may allocate. `Engine::process` then only reads the
  blocks and events it was given and writes the blocks it was given. The engine owns its
  scratch buffers; processors own their state; neither touches the allocator in the render
  path.
- **The graph is a DAG compiled by insertion order.** A node may read an output of an earlier
  node or an external input, never itself or a later node. Feedback belongs inside one
  processor, where its delay is explicit. There is no hidden reordering and no latency
  compensation yet.
- **Events are sample-offset parameters.** `Event::Parameter { node, parameter, frame, value }`
  is applied by the node at that frame within the block. The reference nodes smooth their
  targets, so a slider move does not click. Events for one node must be in frame order. The
  entry point the UI uses sends frame 0.
- **The audio callback is a conversion seam, not a scheduler.** It drains at most 128 queued
  events, splits any device buffer larger than the engine's prepared maximum into sub-blocks,
  calls `Engine::process`, converts the planar `f64` output to the device's interleaved format
  with `dasp_sample`, and publishes atomics for peak, clipping, callback count, frames, errors
  and overflow. It never locks, allocates, logs, reads a file or opens a device.
- **The UI does not hold the engine.** The worker owns the `Output`, including the cpal
  `Stream`; the page and the worker share only a cloneable `OutputHandle` (an `Arc<Mutex<…>>`
  around the lock-free producer, so the mutex is control-side only) and atomics. Dropping the
  `Output` stops the callback.
- **The value graph is not the audio graph.** `vn-graph` remains the authoring model for the
  canvas and its `Value` evaluator. `vn-audio` does not depend on it. A future bridge may
  compile an authored graph into an audio plan, but a per-value evaluation is not a render
  plan.

### The Audio screen

`Abrir saída` opens a stream **silent**: both voice envelopes are prepared with their gates
closed, and `Tocar sinal` is the only thing that opens them. `Parar sinal` closes both gates and
lets the envelopes release without closing the stream; opening the device never starts a signal
by itself, and closing or replacing the stream clears the signal state. The page lays out two
voices above a mixer. Each voice has `Fonte`, `Frequência`, an `Envelope` group, `Ganho` in dB
and `Pan`; the master row has `Ganho` and the transport; the filter card has the DC-blocker
switch, type, form, logarithmic cutoff and Q; the meter is the stereo meter described below.

The signal, envelope, strip, mixer, DC blocker and filter are `vn-audio` nodes. A channel is
`Signal → Envelope → ChannelStrip`; the two channels enter a `Mixer` whose master gain is the
second knob on the master row, then a `DcBlocker` and a `Filter` before the output. The source
covers sine, triangle (two-point PolyBLAMP), square and sawtooth (PolyBLEP), deterministic white,
pink and brown noise, DC, a one-sample impulse and a repeating 20 Hz–20 kHz logarithmic sine
sweep. Frequency is the pitch for the tonal shapes, the impulse rate for `Impulse`, the cutoff
of a one-pole noise filter for the three noise colors, and ignored for `Dc` and `Sweep`; a
caption says so when a source ignores it. A `WAVEFORM` event crossfades between shapes with a
5 ms one-pole.

The channel strip applies a smoothed gain in dB and a stereo balance: centre is unity on both
sides and moving toward a side attenuates the other. The mixer sums the two stereo channels
without normalisation and applies a smoothed master gain. The DC blocker is a 10 Hz high-pass
with a click-free bypass. The filter has `Desligado`, low-pass, high-pass, band-pass and notch
responses, a one-pole or topology-preserving biquad form (band and notch always use the
biquad), a logarithmic cutoff and a Q for the biquad; cutoff, Q, form and response all move
through short crossfades. The ADSR times are milliseconds: attack rises to full scale, decay
falls to the sustain percentage and release falls to zero from the current level; the sustain
level glides when it changes.

Every control's label, unit, range, default and choice list comes from `vn-audio` itself:
`Signal::PARAMETERS`, `Envelope::PARAMETERS`, `ChannelStrip::PARAMETERS`,
`Mixer::PARAMETERS`, `DcBlocker::PARAMETERS` and `Filter::PARAMETERS` (also reachable through
`Processor::parameters()`). `AudioUi` initialises its defaults from those descriptors, and the
page's number, log, pan, choice and switch controls are generic over a descriptor: the layout
is bespoke, the parameter surface is not. The log cutoff uses `vn_ui::widgets::slider_log_f64`;
the other numeric controls use `slider_f64`, the pan control keeps its centre tick and L/R
value, and choices and switches use the kit's dropdown and switch.

The page's output meter implements the widget drawn in
[`mockups/audio-meter.html`](mockups/audio-meter.html) (rendered beside it as
`audio-meter.png`): the device layer publishes a left and a right peak for the last callback,
the page draws a stereo −60 to 0 dBFS scale with a peak hold that falls at 20 dB/s, a state pill
and a latched clip count with a `limpar` link. The hold and the clip latch live on the control
side; the callback adds only the two peak atomics to the stores it already makes. The frames,
callback and error counters stay in the Estado card.

The approved [`mockups/audio-mixer.html`](mockups/audio-mixer.html) remains the design
reference for the two-channel mixer, pan and master filter. The page adds the ADSR group, the
wider source list and the metadata-driven controls that were approved after that mockup.

### Measurements

The audio tests live in `crates/vn-audio/tests/` and share the rendering and measurement helpers
in `common/mod.rs`. They drive only the public engine API and contain no platform code, so the
same test binaries run on Windows, macOS and Linux.

- `sources.rs` measures a sine's harmonic residual, the alias power of the triangle before and
  after PolyBLAMP, the spectral slope of white, pink and brown noise, the high-band change from
  the noise filter's frequency, DC and impulse positions, and the zero-crossing-rate rise of the
  sweep. At 48 kHz the white, pink and brown slopes are measured at about 0, −3.2 and −6.1
  dB/octave; the triangle's alias power at 5 and 10 kHz is at least 8 dB below the naive shape.
- `processing.rs` measures per-channel gain and pan, the mixer sum and master gain, one-pole and
  biquad low-pass/high-pass/band-pass/notch responses at cutoff, the biquad stopband, the DC
  blocker and its bypass, the ADSR levels at sample-accurate times, and a smoothed gain change.
  The filter cutoff response is also measured at 44.1 and 96 kHz. The cutoff responses land at
  −3.01 dB, the test's stopband is below 0.2 amplitude and its passband above 0.95.
- `parameters.rs` checks that every reference processor declares self-consistent metadata, that
  its ids match the event constants, and that the page labels, units, ranges and choice labels
  are the engine's values.
- `no_alloc.rs` runs the render path under `assert_no_alloc`: a gain, a signal generator and the
  full two-voice mixer/filter chain with parameter events over 64 consecutive blocks.

The tests deliberately do not assert wall-clock throughput; the gate runs an unoptimised test
profile, so a timer would measure the machine rather than the engine. The real-time contract is
checked by the allocation guard and by bounded block/event work, not by a benchmark threshold.
The CI workflow runs the same gate on Ubuntu, Windows and macOS, so these tests are compiled
and run on all three platforms.

### The real-time promise, and its limits

`unsafe_code = "forbid"` is enforced for every source file we write. `vn-audio` is in the
purity audit (`xtask audit`), so its production code cannot name a filesystem, process, socket
or sleeping thread. The render path's allocation-free promise is tested by a separate
`assert_no_alloc` test binary: a gain, a signal generator and the full two-voice
mixer/filter chain with parameter events all render consecutive blocks under the guard.

It is a *memory-safety* promise, not by itself a real-time guarantee:

- Operating-system audio needs FFI. `cpal` contains the `unsafe` that talks to WASAPI,
  CoreAudio and ALSA. Our code stays safe; the binary does not have zero `unsafe`.
- A host can crash or hang inside `cpal`; a device can disappear. This layer counts those
  events; it does not pretend it can prevent them.
- A third-party `Processor` can ignore the contract and allocate, block or panic. The trait
  documents the duty; the engine does not catch unwinds around a node. The reference nodes
  are tested and obey it.
- Real-time thread priority is requested through cpal on the backends that support it. A
  denied promotion is not fatal and not silent (cpal reports it); it is not a hard guarantee.
- The `dasp_sample` conversion is not dithered. Integer device formats can carry the
  truncation/rounding error of that conversion; a TPDF dither at the integer boundary is a
  later quality item.

## Device stack

The first slice uses **cpal's baseline host**: WASAPI (shared mode) on Windows, CoreAudio on
macOS, ALSA on Linux. The engine is built for the exact rate the stream requests; if the
device does not expose that rate, opening fails rather than silently resampling. On Linux the
build needs the ALSA development headers; this is not a pure-cargo build there. ASIO, JACK,
PipeWire and PulseAudio are not enabled in the default feature set yet. Optional `realtime-dbus`
on Linux uses rtkit through D-Bus and needs the distribution's D-Bus development package.

An earlier single-generator slice was exercised on this machine through a real S/PDIF endpoint:
a 48 kHz stereo stream, 2-channel f32, callback buffer reported as 480 frames, zero device
errors and a peak that matched the gain setting. That run validated the device layer and the
stereo meter; the Audio page's current two-voice envelope/mixer/filter graph and its
descriptor-driven controls have engine-level measurements and render tests but have not had a
new hardware run on that endpoint. macOS and Linux are compiled by the gate and the audio tests
are platform-neutral, but no hardware run in this change; that is a test gap, not a claim.

## Dependencies and why

| Dependency | Licence | Why it is here |
| --- | --- | --- |
| `cpal` 0.18 | Apache-2.0 | The only cross-platform device layer that is small, maintained and already has WASAPI/CoreAudio/ALSA with event callbacks and timestamps. It also carries the FFI and the real-time priority request. |
| `rtrb` 0.4 | MIT OR Apache-2.0 | The wait-free SPSC queue between the control side and the callback. Not invented here. |
| `assert_no_alloc` 1.1 (tests only) | BSD-1-Clause | Fails a test if the render path calls the allocator. It is not linked into a playing build. |

`fundsp`, `rubato`, `symphonia`, `hound`, `midir` and the plugin adapters remain planned
dependencies of later milestones; none is used by this slice. The current DSP is still small on
purpose: one signal generator, one ADSR envelope, one stereo channel strip, one stereo mixer,
one DC blocker and one stereo filter. There is no oscillator bank, modulation matrix,
resampler or plugin host behind them.

## Risks and gaps (what later milestones must close)

1. **No capture, recording or full duplex.** The engine refuses an engine with external input
   channels in `Output::start`; there is no input stream implementation at all.
2. **No device recovery.** Device changed/unplugged and stream errors are counted on
   `OutputStatus`; the user stops and restarts. The callback never re-opens a device.
3. **No internal resampling.** Files and streams at different rates need `rubato` and a clear
   policy for which side is converted. Today that is an error.
4. **No high-rate/bit-perfect Windows path.** WASAPI shared mode may resample. Exclusive mode
   is not exposed by cpal 0.18 and ASIO is not integrated; neither should be promised until a
   spike measures it on real hardware.
5. **No dither at integer device formats.** Conversion is correct but undithered.
6. **No latency compensation.** A future processor with lookahead needs the graph to report
   and align latency. There is no such machinery yet.
7. **No transport, tempo map, MIDI or automation timeline.** `Event` has only the parameter
   variant; every node sees frame offsets within the current block. There is no public offline
   render driver yet, although the engine is deterministic when called off the audio thread.
8. **No structural graph editing while running.** Parameters are live; adding/removing nodes
   means stop, rebuild and start. Lock-free graph swaps are a later feature, using a
   preallocated engine and deferred destruction.
9. **No plugin host or exporter.** There is no CLAP/VST3/AU/CLAP-validator surface yet, and no
   in-app processor adapter beyond the internal trait. The engine was shaped so this can be an
   adapter; it has not been built.
10. **No VST2.** Old licensing and no clean modern path; not a goal.
11. **No channel layout or downmix policy.** Channels are flat counts; a 5.1 file cannot ask
    for a specific layout. A surround configuration is a later interface. The output meter is
    stereo only: `OutputStatus` exposes peaks for channels 0 and 1 plus the global peak, so an
    N-channel meter needs a per-channel array and is not part of this slice.
12. **No engine/IO no-allocation guard around the device callback itself.** The engine render
    path has one; the callback's conversion path is reviewed and simple, but the guard test
    starts at the engine, not at cpal's callback closure.
13. **Thread priority and Linux D-Bus are environment-dependent.** Denial is reported by the
    host where its API exposes it; this is not a hard real-time operating system.
14. **Only the reference application uses it.** The two-consumer admission rule is met by the
    deliberate, recorded audio foundation exception; the next real audio application is the
    API review.
15. **Hardware matrix.** Only Windows was exercised by hand for this slice. macOS and Linux
    need a real-device run before the quality claims in the plan are treated as measured.
16. **The reference voice is a test voice, not a synth.** It has one ADSR per source, a
    smoothed stereo channel strip, a mixer and a filter, but no voice allocation, oscillator
    bank, LFO or modulation matrix, and no oversampling beyond the first-order PolyBLEP and
    two-point PolyBLAMP corrections. The calibration sweep is a fixed 5 s 20 Hz–20 kHz
    logarithm, the noise filter is one-pole only and the parameter descriptors do not yet feed
    an automation lane or a plugin adapter. The page is a container for a handful of fixed
    nodes, not a general signal-chain editor.

## Non-goals

- A DAW timeline, arrangement view, mixer automation lanes or a general visual audio
  programming language.
- Network audio, streaming services and telemetry.
- A plugin GUI host, plugin sandboxing or plugin marketplaces in this foundation.
- VST2, DSD playback, mobile targets and a browser build.
- Reimplementing lock-free queues, sample-rate converters, resamplers or codecs that the
  ecosystem already has under a compatible licence.

## Next

The signal chain from the approved [`mockups/audio-mixer.html`](mockups/audio-mixer.html) is now
implemented, together with the ADSR voice, the extra noise and calibration sources, the
noise filter and the engine-owned parameter descriptors. The tests above are the quality
gate for that slice; the open gaps at the end of the previous section are the honest boundary
of what it does not yet do.

The M3 slice then decodes and plays a file on a worker thread through the same engine, adds
MIDI input with timestamps from the stream clock, introduces `rubato` for the rate mismatch,
adds a public offline render/WAV path, then PDC. After that comes the adapter crates for
CLAP/VST3 (M4) and the platform/backend work (ASIO, exclusive mode, PipeWire/JACK, dither, soak
and hardware matrix). Each should land with its own row in this page's gaps list and its own
tests; nothing here counts as finished because a crate compiles.
