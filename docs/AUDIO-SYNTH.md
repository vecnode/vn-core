# Audio synthesizer

The synthesizer core lives in `vn-audio` (MIT): pure Rust, no I/O and no `unsafe`. It is a
voice-graph library and a set of processors; the reference application builds its 32-voice
instrument from them. This page describes what exists now. The wider audio contract is in
[`AUDIO.md`](AUDIO.md), the page is in [`AUDIO-UI.md`](AUDIO-UI.md), and the patch examples are
in [`presets/README.md`](../presets/README.md).

## 1. What a voice is made of

A prepared synth graph is built by `VoiceBuilder` and addressed through a stable-key
`VoiceAtlas`. Every voice has its own stable key range; shared nodes sit before or after that
range. The fixed nodes are:

- **`VoiceAllocator`** — a fixed-capacity MIDI-note allocator (up to 64 voices; the reference
  application prepares 32). It handles note on/off, retrigger, voice stealing, sustain, mono
  and polyphonic **legato** (a held voice reused or stolen in legato mode keeps its envelopes
  and per-voice LFO), a live 1–32 polyphony limit, note velocity and `Portamento` with the
  Off/Auto/On `PortamentoType`. A pure `tracked_velocity` helper applies the global velocity
  track at allocation. A note-on seeds the voice signal's aftertouch with its velocity, Helm's
  fallback for keyboards without aftertouch.
- **`VoiceSignal`** — the per-voice control channels: velocity, key, channel aftertouch, gate,
  normalised performance pitch bend, mod wheel (CC 1), raw pitch wheel and a deterministic
  per-voice random. It is both a matrix source and a set of playback-rate control inputs.
- **Voice activity** — the built-in SimpleVoice and RoutedVoice chains share one atomic flag
  per voice. `VoiceSignal` raises it when a gate opens and the amplitude envelope lowers it
  when its release reaches silence. While it is down, `OscStack`, `Filter`, `Gain`,
  `ChannelStrip`, `ModulationMatrix`, the per-voice `Lfo` and the filter/modulation envelopes
  write silence without running their DSP, while still applying parameter events. The
  amplitude envelope and voice signal keep running so the next gate wakes the voice; a custom
  `VoiceTemplate` is not given the flag and keeps its previous behaviour.
- **`OscStack`** — two full oscillators, each with twelve band-limited waveforms, unison up to
  15, detune, stereo spread, transpose (±48 semitones), fine tune (±100 cents), harmonize and
  level. Unison uses Helm's `1 / sqrt(floor(voices / 2) + 1)` gain table, and the voice graph
  ends with Helm's ±2.1 `HardClip` master ceiling (the stack itself has a wide safety clamp).
  The single-voice band-limited peak shape is deliberately vn-core's own. The stack also has
  a sub oscillator (waveform, phase shuffle, level, one/two-octave choice), seeded white noise,
  bidirectional sine cross-modulation, hard sync, a one-period feedback loop with
  amount/transpose/tune, saturation, pulse width and portamento time.
- **`Lfo`** — thirteen waveform codes, rate 0.01–20 Hz, depth, phase and reset. Shared LFOs
  run before the voices; a per-voice LFO resets on note-on. The control side also maps the
  Seconds/Tempo/Dotted/Triplet selector and the free/retrigger/playhead choices to an
  effective rate and reset events.
- **`Envelope`** — delay, hold, attack, decay, sustain and release with a 0–100% curve and an
  optional readback of the shaped control level. Attack is linear; decay and release use
  Helm's exponential law (over the stated time the distance to sustain, or to zero, shrinks to
  `1/256`). A voice can carry an amplitude, a filter and a modulation envelope. All seven time
  parameters also have audio-rate modulation inputs; the default template wires the amplitude
  envelope's time inputs. The routed template splits the amplitude envelope into a
  control-level generator before the matrix and a linear gain after the oscillator, so
  `amp_envelope` can be a route source without closing a cycle.
- **`Filter`** — response codes for off, low-pass, high-pass, band-pass, notch, the 12 and
  24 dB pass responses, the 12/24 dB low-band-high blend, and low/band/high shelves; one-pole
  and topology-preserving biquad forms. The 24 dB responses are Helm's square-root-resonance
  two-stage state-variable chain with the inter-stage soft clip. Cutoff, Q, drive, keytrack,
  blend, shelf gain and a
  dedicated filter-envelope depth in semitones are live. Cutoff, Q, the keytrack-note input,
  the filter-envelope input, blend, drive, keytrack amount and envelope depth have optional
  audio-rate modulation inputs.
- **`Gain`** and **`ModulationMatrix`** — the voice matrix holds up to 32 route rows, each
  multiplying a source by a signed depth into a target. The routable source catalogue is
  velocity, note, aftertouch, gate, performance pitch bend, random, filter/modulation/amplitude
  envelopes, the per-voice LFO, shared LFO 1/2, the step sequencer, mod wheel and raw pitch
  wheel. The amplitude envelope is a poly source at its control level (`0..=1`), so it cannot
  drive a shared target and cannot also drive its own time parameters.
  A prepared plan fixes the source/target pairs; depths are live. Targets now cover gain,
  cutoff, the amplitude/filter/modulation envelope times, oscillator pitch/levels/shape and
  feedback, filter resonance/blend/drive/keytrack/envelope depth, and per-voice LFO rate and
  depth. R3 adds the shared matrix, the shared performance source and the shared LFO, effect
  and master gain targets; shared targets accept only mono sources. Validation refuses an
  unknown key, an unavailable node, a duplicate pair, more than 32 voice or 16 shared rows, a
  non-finite depth, a kind mismatch, an envelope cycle, the per-voice LFO source-to-own-target
  cycle and a shared LFO that is both a shared-matrix source and a shared target. The contract
  is in [`AUDIO-ROUTING.md`](AUDIO-ROUTING.md).
- **Effects** — `Distortion` (soft clip, hard clip, linear fold, sine fold; drive and mix),
  `Delay` (time, feedback, mix, fractional read), `Reverb` (damping, feedback, mix; comb and
  all-pass network, Helm's `0.015` input gain and equal-power mix), `Formant` (four parallel
  gained band-pass bands driven by Helm's MIDI/decibel vowel tables, X/Y vowel morph plus
  per-band tune/resonance/level offsets and the vowel's total output gain) and `Stutter`
  (repeat rate, resample rate, softness; Helm's capture/loop clock and cosine window). The
  tuner offsets are converted to linear frequency/Q/gain scales on the event and smoothed as
  scales, so the render path does not call a transcendental per sample. They are a master tail
  after the voice sum and the DC blocker, bypassed by default, with smoothed bypass and
  parameters.
- **Patterns and transport** — `StepSequencer` is a shared generator with 32 signed steps,
  active-step count, tempo, steps/beat, smoothing, reset and value/position readback.
  `Arpeggiator` remains the pure held-note order generator with five orders, up to four octaves,
  gate and deterministic random. `ArpeggiatorNode` is the audio-rate transport: it owns the
  sample-rate step clock and a private voice allocator, and emits note events through the
  graph's generated-event path at the exact frame of each step. The reference application
  sends the node only held-note changes and control targets.
- **Input** — `MidiParser` turns MIDI 1.0 bytes into messages with channels preserved: notes,
  pressure, controllers, 14-bit pitch bend, running status, SysEx skipping and typed RPN data
  entry (`Rpn`, with the RPN selection bytes still decoded as controllers). The reference
  application opens one operating-system MIDI port through `midir` on its worker and routes
  channels to the allocator. It applies RPN 0 (global bend range) and RPN 6 (lower/upper MPE
  member counts), keeps a per-channel timbre (CC 74) value that reaches the voice as a separate
  `timbre` source, and with no zone configured keeps the legacy channel-per-note member
  mapping.
- **Readback** — `ModulationReadback` publishes 16 per-voice source slots through atomics:
  velocity, key, aftertouch, gate, three LFOs, poly LFO, filter/modulation/amplitude envelopes,
  step sequencer, pitch wheel, mod wheel, random and timbre. `VoiceTraceReadback` publishes a
  bounded decimated waveform ring per voice (`VOICE_TRACE_CAPACITY` = 128 points, one every
  `VOICE_TRACE_DECIMATION` = 8 output samples) through atomics. The render path writes once per
  block (or once per decimated sample for the trace) and never waits for the UI.

The preview helpers (`OscWaveform::preview`, `LfoWaveform::preview`, `filter_response_db` and
the related functions) are pure control-side drawings; they do not touch the render path.

## 2. The prepared Synth graph

`synth_graph(sample_rate)` and `synth_graph_with_routes(sample_rate, &routes)` in the
reference application prepare 32 voices with:

- two shared mono LFOs and one per-voice LFO;
- amplitude, filter and modulation envelopes per voice;
- a per-voice filter and gain;
- a route-aware matrix whose rows are the supplied route list (up to 32). The default new
  patch has two routes: velocity → amplitude gain at 1.0 and the step sequencer → cutoff at
  0.5. The legacy 19-row table used to migrate version-2 patches is in
  [`AUDIO-ROUTING.md`](AUDIO-ROUTING.md) section 1;
- a five-node master effects chain (distortion, delay, reverb, formant, stutter);
- a tempo-synced step sequencer and a modulation-source readback;
- stable voice keys, so the page can address every voice without rebuilding.

`VoiceBuilder::build()` still builds the fixed legacy 19-row template for library callers;
the reference application uses `VoiceBuilder::build_routed` with the patch's route list. A
route-set change prepares a new plan and installs it at a block boundary; a depth change stays
on the live parameter rail. R2 target inputs on the oscillator, filter and per-voice LFO are
enabled only when the route list names them.

The Signal & mixer test bench (reached from the Info panel) keeps its own separate
two-voice prepared graph. The graphs are prepared off the audio thread and installed at a
block boundary; the Analysis view (also reached from Info) reads the bounded output tap of
whichever graph is running. Both carry a control back to Synth.

## 3. Patch documents and factory presets

`SynthPatch` is the reference application's versioned control document (version 3). It stores
control values, not graph keys or DSP state: oscillator, three envelopes, three LFOs, the route
list, effects, tempo, step pattern, arpeggiator, polyphony, velocity track, portamento type,
master gain, DC blocker, filter controls, filter-envelope depth and pitch-bend range. Missing
fields fall back to the control's default, and a document newer than the build is refused
rather than guessed.

A version-2 document has no `routes`; its fixed 19-row `matrix_depths` are migrated through
the legacy table when the bank is read or the patch is applied, and zero-depth rows are
dropped. New saves write version 3 and never write the legacy depth array. The app lists the
embedded **24-patch factory bank** together with the user's local JSON bank; the factory
patches are version 3 with equivalent route lists, and an older local bank is upgraded before
a later save rewrites it. The factory bank is original vn-core work: its patches are not
imported from another synthesizer, and its names and values are defined in
[`presets/factory.json`](../presets/factory.json). A user patch with the same name shadows the
factory entry. The bank is described in [`presets/README.md`](../presets/README.md).

## 4. Tests and measured evidence

The synth tests cover the voice allocator (including the live polyphony limit, velocity-track
curve and portamento type), LFO waveforms and reset, the oscillator stack and its twelve
waveforms, sub oscillator, noise, feedback, cross-modulation and mixer levels, three envelopes
with delay/hold/curve, envelope-time targets, the filter responses and modulation inputs, the
route catalogue and validation, the route-aware template and the legacy fixed template, the R2
oscillator/filter/per-voice-LFO targets with a direct node test for each, the matrix sources
and depths, the readback, the five effects, the step sequencer with its reset trigger, the
arpeggiator, MIDI parsing and pitch bend, the voice builder, pure preview helpers and
allocation-free render paths. The allocation guard also runs a routed graph with R2 oscillator,
filter and LFO targets. F1/M1 tests cover the formant band offsets and control-side response,
the per-voice waveform trace (also in the allocation guard for the full synth graph), the
timbre source, RPN data-entry decoding, RPN null/NRPN cancellation and the application's
bend-range and zone policy. The reference application's tests cover the version-2→3 route
migration, route-options validation, the R1/R2 target catalogue and the route editor. The
harmonic/alias profile covers the sine, saw, square and triangle at 44.1, 48 and 96 kHz; a
complete step/pyramid alias table is not recorded, and no hardware MIDI capture is part of the
automated suite.

## 5. Current limits

The E1–E10 Helm engine/DSP gaps (envelope law, filter response, reverb gain, formant gain,
unison, oscillator peak decision, stutter, audio-rate arpeggiator, steal-legato and aftertouch
fallback) are resolved and guarded by `crates/vn-audio/tests/helm.rs`; the remaining items —
MIDI learn, patch/bank compatibility and host features — are in
[`AUDIO-HELM-GAPS.md`](AUDIO-HELM-GAPS.md).

- **The route set is fixed for a prepared plan.** R1/R2 support up to 32 voice routes from the
  catalogue; depth is live, and a changed source, target, added row or removed row prepares a
  new plan. R2 adds oscillator pitch/levels/shape/feedback, filter resonance/blend/drive/
  keytrack/envelope depth and per-voice LFO rate/depth. R3 adds the shared matrix, the shared
  performance source, the four shared LFO controls, master gain and the thirteen effect targets
  (shared targets accept only mono sources, up to 16 shared rows); R4a adds the amplitude
  envelope as a poly source at its control level. The Helm reference evidence is recorded in
  [`AUDIO-HELM.md`](AUDIO-HELM.md). The contract and work order are in
  [`AUDIO-ROUTING.md`](AUDIO-ROUTING.md).
- **The arpeggiator is audio-rate; LFO/step sync conversions are still control-side.** The
  step sequencer is sample-rate and `ArpeggiatorNode` now owns the arpeggiator's sample-rate
  step clock and voice allocations, so a stalled UI can no longer make an arpeggiator note
  late. The LFO and step-sequencer Seconds/Tempo retrigger conversions still schedule their
  resets from the control side.
- **Per-voice analysis is a bounded trace, not a capture.** The readback publishes the
  amplitude, filter/modulation envelope and poly-LFO levels once per block, and the waveform
  trace keeps the last 128 decimated samples per voice (one every 8th output sample). A reader
  can see one previous-pass sample while the writer wraps; there is no per-sample or longer
  history.
- **Formant is a four-band macro with a tuner.** Per-band tune (semitones relative to the
  morphed vowel), resonance (percent of the morphed Q) and level (decibels) are implemented
  and smoothed; the tuner offsets have no modulation-matrix targets of their own (X/Y do).
- **Effects are a master tail.** Formant and stutter are not placed per voice.
- **MIDI/MPE.** RPN data entry is typed and the application applies RPN 0 and RPN 6; the
  bend range is global rather than per member channel, zone configuration is session state and
  is not stored in a patch, and MPE timbre (CC 74) is a separate source but master-channel
  timbre is shared across voices. MPE member routing is channel preservation plus per-note
  routing on member channels and falls back to the legacy channel-per-note mapping when no
  zone is configured.
- **Hosting.** VST/AU/LV2/CLAP hosting is deferred by product decision.
