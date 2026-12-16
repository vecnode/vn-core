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
  application prepares 32). It handles note on/off, retrigger, voice stealing, sustain,
  mono/legato, a live 1–32 polyphony limit, note velocity and `Portamento` with the
  Off/Auto/On `PortamentoType`. A pure `tracked_velocity` helper applies the global velocity
  track at allocation.
- **`VoiceSignal`** — the per-voice control channels: velocity, key, channel aftertouch, gate,
  normalised performance pitch bend, mod wheel (CC 1), raw pitch wheel and a deterministic
  per-voice random. It is both a matrix source and a set of playback-rate control inputs.
- **`OscStack`** — two full oscillators, each with twelve band-limited waveforms, unison up to
  15, detune, stereo spread, transpose (±48 semitones), fine tune (±100 cents), harmonize and
  level. The stack also has a sub oscillator (waveform, phase shuffle, level, one/two-octave
  choice), seeded white noise, bidirectional sine cross-modulation, hard sync, a one-period
  feedback loop with amount/transpose/tune, saturation, pulse width and portamento time.
- **`Lfo`** — thirteen waveform codes, rate 0.01–20 Hz, depth, phase and reset. Shared LFOs
  run before the voices; a per-voice LFO resets on note-on. The control side also maps the
  Seconds/Tempo/Dotted/Triplet selector and the free/retrigger/playhead choices to an
  effective rate and reset events.
- **`Envelope`** — delay, hold, attack, decay, sustain and release with a 0–100% curve and an
  optional readback. A voice can carry an amplitude, a filter and a modulation envelope. All
  seven time parameters also have audio-rate modulation inputs; the default template wires the
  amplitude envelope's time inputs.
- **`Filter`** — response codes for off, low-pass, high-pass, band-pass, notch, the 12 and
  24 dB pass responses, the 12/24 dB low-band-high blend, and low/band/high shelves; one-pole
  and topology-preserving biquad forms. Cutoff, Q, drive, keytrack, blend, shelf gain and a
  dedicated filter-envelope depth in semitones are live. Cutoff, Q, keytrack and the envelope
  have optional audio-rate modulation inputs.
- **`Gain`** and **`ModulationMatrix`** — the matrix multiplies up to 19 source rows by signed
  depths and feeds the voice's gain, cutoff and envelope-time targets. Sources include the
  three LFOs, the poly LFO, the filter and modulation envelopes, velocity, key, aftertouch,
  gate, pitch bend, mod wheel, raw pitch wheel, random, the step sequencer, and an
  analysis-only amplitude-envelope readback. Routes are fixed at build; depths are live.
- **Effects** — `Distortion` (soft clip, hard clip, linear fold, sine fold; drive and mix),
  `Delay` (time, feedback, mix, fractional read), `Reverb` (damping, feedback, mix; comb and
  all-pass network), `Formant` (four parallel bands with an X/Y vowel morph) and `Stutter`
  (repeat rate, resample rate, softness). They are a master tail after the voice sum and the
  DC blocker, bypassed by default, with smoothed bypass and parameters.
- **Patterns** — `StepSequencer` is a shared generator with 32 signed steps, active-step count,
  tempo, steps/beat, smoothing, reset and value/position readback. `Arpeggiator` is a pure
  held-note order generator with five orders, up to four octaves, gate and deterministic
  random; the reference application clocks it on the control side.
- **Input** — `MidiParser` turns MIDI 1.0 bytes into messages with channels preserved: notes,
  pressure, controllers, 14-bit pitch bend, running status and SysEx skipping. The reference
  application opens one operating-system MIDI port through `midir` on its worker and routes
  channels to the allocator (channel 1 broadly, channels 2–16 as MPE member channels).
- **Readback** — `ModulationReadback` publishes 15 per-voice source slots through atomics:
  velocity, key, aftertouch, gate, three LFOs, poly LFO, filter/modulation/amplitude envelopes,
  step sequencer, pitch wheel, mod wheel and random. The render path writes once per block and
  never waits for the UI.

The preview helpers (`OscWaveform::preview`, `LfoWaveform::preview`, `filter_response_db` and
the related functions) are pure control-side drawings; they do not touch the render path.

## 2. The prepared Synth graph

`synth_graph(sample_rate)` in the reference application prepares 32 voices with:

- two shared mono LFOs and one per-voice LFO;
- amplitude, filter and modulation envelopes per voice;
- a per-voice filter and gain;
- a 19-row matrix in this order:

| Row | Source → target |
| ---: | --- |
| 0 | velocity → gain |
| 1 | shared LFO 1 → cutoff |
| 2 | shared LFO 2 → cutoff |
| 3 | per-voice LFO → cutoff |
| 4 | filter envelope → cutoff |
| 5 | modulation envelope → cutoff |
| 6 | velocity → amplitude attack |
| 7 | modulation envelope → amplitude decay |
| 8 | aftertouch → cutoff |
| 9 | aftertouch → gain |
| 10 | note → cutoff |
| 11 | gate → gain |
| 12 | velocity → amplitude decay |
| 13 | aftertouch → amplitude attack |
| 14 | modulation envelope → amplitude release |
| 15 | raw pitch wheel → cutoff |
| 16 | mod wheel → cutoff |
| 17 | per-voice random → cutoff |
| 18 | step sequencer → cutoff |

- a five-node master effects chain (distortion, delay, reverb, formant, stutter);
- a tempo-synced step sequencer and a modulation-source readback;
- stable voice keys, so the page can address every voice without rebuilding.

The Signal & mixer tab keeps its own separate two-voice prepared graph. The two graphs are
prepared off the audio thread and installed at a block boundary; the analysis tab reads the
bounded output tap of whichever graph is running.

## 3. Patch documents and factory presets

`SynthPatch` is the reference application's versioned control document (version 2). It stores
control values, not graph keys or DSP state: oscillator, three envelopes, three LFOs, the
matrix depths, effects, tempo, step pattern, arpeggiator, polyphony, velocity track, portamento
type, master gain, DC blocker, filter controls, filter-envelope depth and pitch-bend range.
Missing fields fall back to the control's default, and a document newer than the build is
refused rather than guessed.

The app lists the embedded **24-patch factory bank** together with the user's local JSON bank.
The factory bank is original vn-core work: its patches are not imported from another
synthesizer, and its names and values are defined in [`presets/factory.json`](../presets/factory.json).
A user patch with the same name shadows the factory entry. The bank is described in
[`presets/README.md`](../presets/README.md).

## 4. Tests and measured evidence

The synth tests cover the voice allocator (including the live polyphony limit, velocity-track
curve and portamento type), LFO waveforms and reset, the oscillator stack and its twelve
waveforms, sub oscillator, noise, feedback, cross-modulation and mixer levels, three envelopes
with delay/hold/curve, envelope-time targets, the filter responses and modulation inputs, the
matrix sources and depths, the readback, the five effects, the step sequencer with its reset
trigger, the arpeggiator, MIDI parsing and pitch bend, the voice builder, pure preview
helpers and allocation-free render paths. The harmonic/alias profile covers the sine, saw,
square and triangle at 44.1, 48 and 96 kHz. A complete step/pyramid alias table is not
recorded, and no hardware MIDI capture is part of the automated suite.

## 5. Current limits

- **Routes are fixed at build.** The 19 source/target pairs above are what the default
  instrument has; only signed depths are live. Targets are gain, cutoff and envelope times.
  There is no patch field for adding a route or changing a target, and oscillator pitch,
  levels, cross-modulation, resonance and effect parameters are not matrix targets. The
  proposed live routing contract and work order are in
  [`AUDIO-ROUTING.md`](AUDIO-ROUTING.md).
- **The arpeggiator clock is control-side.** The step sequencer is sample-rate, but the
  arpeggiator and LFO/step sync conversions use scheduled control-side events. An extreme rate
  or a stalled UI can make a note late. An audio-rate transport and arpeggiator node are not
  implemented.
- **Per-voice analysis is envelope-only.** The readback's amplitude-envelope slot is
  analysis-only; per-voice waveform and per-voice LFO traces are not published.
- **Formant is a four-band macro.** A per-band tuner and an X/Y pad are not implemented.
- **Effects are a master tail.** Formant and stutter are not placed per voice.
- **MIDI/MPE.** RPN parsing, MPE zone configuration and MPE timbre (CC 74) are not
  implemented. MPE member routing is channel preservation plus per-note routing on channels
  2–16.
- **Hosting.** VST/AU/LV2/CLAP hosting is deferred by product decision.
