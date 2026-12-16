# Audio A7 — from a signal engine to a polyphonic synthesizer core

**Status (2026-12-16, 0.5.2).** `vn-audio` is a pure, real-time,
allocation-free signal engine with a small reference node set. It is not yet a full
synthesizer engine. A7.1 (voice allocation with sustain, mono/legato and `Portamento`), A7.2
(the LFO generator), A7.3 (the bounded audio-rate modulation matrix and per-voice routing) and
A7.6 (the voice builder and note-event atlas) are delivered, together with the A7.4 oscillator
stack (`OscStack`), which now carries twelve periodic waveforms and a sub-oscillator shuffle.
The matrix has live signed row depths, and the default voice template carries shared LFOs, a
per-voice filter and velocity gain. The first H2 voice-parity slices are delivered: two shared
mono LFOs plus one per-voice LFO, amplitude, filter and modulation envelopes with
delay/hold/curve and envelope-time inputs, a seeded noise source, a two-choice sub octave,
12/24 dB low/high/band and blended pass filters, low/band/high shelves with drive and
invertible keytrack, the second oscillator's own unison bank, Helm-style per-oscillator
transpose/tune/harmonize, bidirectional cross modulation, an explicit primary level and measured
harmonic/alias profiles at 44.1, 48 and 96 kHz. The H3 slice and live modulation-source
readback are delivered: five master-tail nodes (distortion, delay, reverb, formant and
stutter), a tempo-synced `StepSequencer` node on matrix row 19, a held-note `Arpeggiator`, a
lock-free atomic readback for every matrix source, a versioned `SynthPatch` bank in the
reference application, and a channel-preserving MIDI/MPE byte parser and pitch-bend path. The
reference application also opens one selected operating-system MIDI input through `midir` on
its worker. Hosting is deferred on request; no host adapter is planned in this line. The
remaining gaps inside A7.3/A7.4/A7.5/A7.6 are listed below. This note
records
what Helm has ([`mtytel/helm`](https://github.com/mtytel/helm)) that the engine does not, what
the slices add in pure safe real-time Rust, and what deliberately stays outside the engine.

The contract and the earlier phases are in [`AUDIO.md`](AUDIO.md). The A5 plan (MIDI,
transport and host adapters) is partially executed: the MIDI parser and the application's
OS MIDI input adapter are delivered, while the transport remains. A7 supplies the voice and
modulation primitives that an A5 transport can feed. Plugin hosting is deferred on request.
The front-end study, visualisation inventory and
Helm-shaped Audio page plan are in [`AUDIO-HELM.md`](AUDIO-HELM.md), with the design reference
at [`mockups/audio-helm.html`](mockups/audio-helm.html). In 0.5.2,
the H1 Synth tab and the pure `vn-ui::audio` view widgets are delivered: the page's keyboard
drives a real allocator over a `VoiceBuilder` plan with two shared LFOs, one
per-voice LFO, three envelopes, a nineteen-row matrix, aftertouch, pitch bend, live
modulation-source meters, a five-node effects chain, an editable step sequencer, a held-note
arpeggiator, a local patch bank and an in-process MIDI/MPE parser/router. The prepared graph
holds 32 voices; the Polyphony control selects 1–32 and defaults to 16.
`VoiceBuilder` still permits up to `MAX_SHARED_LFOS` (three) shared LFOs, adds an optional
per-voice LFO and optional filter/modulation envelopes, and adds an optional master filter,
effects chain and step sequencer after the DC blocker; the default template gives each LFO
its own live cutoff row and the step sequencer the last row when enabled.

## 1. The comparison

Helm is a 32-voice polyphonic synthesizer with two oscillators (up to 15 unison voices each),
a sub oscillator, cross modulation, oscillator feedback/saturation, 12 waveforms, blendable
12/24 dB low/band/high filters, low/band/high shelf filters, two monophonic and one
polyphonic LFO, a modulation matrix with polyphonic aftertouch, a step sequencer, an
arpeggiator and effects (formant filter, stutter, delay, distortion and reverb). Its
interface is an interactive instrument; its preset and modulation UX are product work on top
of those primitives.

| Helm capability | What `vn-audio` has now | What is missing here |
| --- | --- | --- |
| 32-voice polyphony and note stealing | `VoiceAllocator` drives a `VoiceBuilder`/`VoiceAtlas` graph: fixed-capacity notes, retrigger, stealing, sustain, mono/legato, `Portamento`, a live 1–32 polyphony limit, `PortamentoType` and sample-accurate gate/frequency events. A pure `tracked_velocity` helper applies the global velocity-track curve at note allocation. The default template carries a per-voice filter, velocity gain, shared and per-voice LFOs, optional envelopes and a master effects chain; the Synth page prepares 32 voices and defaults to an allocation limit of 16. | More voice-policy details, MPE zone/timbre configuration and the A5 transport clock. |
| Note input, velocity, aftertouch | `VoiceSignal` carries velocity, key, aftertouch, gate, normalized performance pitch bend, mod wheel, raw pitch wheel and a per-voice random as audio-rate channels; the Synth page has a keyboard, aftertouch, mod-wheel and pitch-bend controls and bend range and sends expression to sounding voices. A pure `MidiParser` decodes notes, pressure, controllers and 14-bit pitch bend with channels preserved; the page routes channel 1 broadly and channels 2–16 per member note, and CC1 reaches the mod wheel. The app opens one selected operating-system MIDI input through `midir` on the worker and feeds its bytes through the same parser. | MPE zone/timbre configuration and host-delivered events. |
| Dual oscillators, sub oscillator with shuffle waveshaping, unison, detune | `Signal` supplies ten calibration waveforms; `OscStack` has two full oscillators, each with its own waveform, transpose, fine tune, unison/detune/spread bank, harmonize switch and level, bidirectional sine cross modulation and hard sync; it also has a seeded white-noise source, a sub oscillator with a one/two-octave choice and phase-shuffle, feedback, saturation, pulse width and twelve periodic waveforms, including Helm's step and pyramid families. | Per-voice phase reset/spread, exact fixed-point waveform tables and Helm's unison `sqrt(1/n)` scaling (the engine keeps its `1/n` normalisation). |
| 12/24 dB low/band/high filters and shelves | `Filter` with off/low-pass/high-pass/band-pass/notch, 24 dB low/high/band answers, 12/24 dB low-band-high pass blends, low/band/high shelves, one-pole and topology-preserving biquad forms; cutoff/Q/drive/keytrack smoothing (keytrack can invert), optional audio-rate cutoff/Q/keytrack/envelope inputs, a dedicated -128..+128 semitone envelope depth and a per-voice filter in the default template. | A control-side response readout including drive, keytrack and envelope depth; Helm's filter style/shelf selection is encoded in the response code, and shelf gain is an explicit decibel parameter rather than Helm's resonance-derived value. |
| Several ADSR envelopes | Per-voice amplitude, filter and modulation envelopes; delay, hold, attack, decay, sustain and release with a curve; a draggable ADSR editor; the filter envelope has a dedicated depth input and the modulation envelope feeds the matrix; amplitude envelope-time targets work from velocity and the modulation envelope. | Helm's full per-envelope time-target routing (the default acyclic template wires only the amplitude envelope because the filter and modulation envelopes are matrix sources), and envelope-time modulation in custom templates where the envelope is not a source. |
| 2 mono + 1 poly LFO, mod matrix, expression sources | `Lfo` with Helm's thirteen waveform codes, phase, reset and up to three shared nodes; `VoiceBuilder` adds an optional per-voice LFO that resets on note-on. `VoiceSignal` (velocity/key/aftertouch/gate/pitch bend, mod wheel, raw pitch wheel and random) and a bounded audio-rate `ModulationMatrix` with live signed depth parameters; the default full template wires 19 rows. `ModulationReadback` publishes each source per voice through atomic slots, and the Synth page draws source chips, row highlights and live meters plus a selected-voice envelope trace. The Synth page maps each LFO's Seconds/Tempo/Dotted/Triplets style to an effective rate, and the two shared LFOs choose Free, Retrigger or Sync to playhead. | Matrix source/target live editing (they are fixed at build) and per-voice waveform/LFO traces. |
| Effects: formant, stutter, delay, distortion, reverb | `Distortion`, `Delay`, `Reverb`, `Formant` and `Stutter` are real-time-safe stereo nodes in a master-tail chain; each starts bypassed, has live parameters and sits behind a smoothed bypass. The Synth page wires all five, and delay time, stutter repeat and stutter resample each have Seconds/Tempo/Dotted/Triplets selectors converted from the shared BPM. | Helm's exact effect algorithms and its per-voice formant/stutter placement; see the parity notes in `AUDIO-HELM.md`. |
| Step sequencer and arpeggiator | A tempo-synced 32-step `StepSequencer` generator node (value and position readback, num-steps, tempo, steps/beat, smoothing and a reset trigger) and a held-note `Arpeggiator` with five orders, octaves and deterministic random; the page edits steps and schedules arpeggiator notes on a control-side lookahead clock. Both choose Seconds/Tempo/Dotted/Triplets, and the page exposes free rates, a division selector and Free/Retrigger/Sync-to-playhead retrigger modes; the step node's step rate has wide enough limits for dotted/triplet divisions. | A sample-accurate A5 transport and an audio-rate arpeggiator node. |
| Presets and a plugin-hostable state | The reference application has a versioned `SynthPatch` JSON bank over the controls; `GraphPlan`, parameter targets and readback exist in the engine. `presets/helm` holds a licensed seed collection of 268 CC-BY 4.0 raw Helm factory patches with per-file author/license metadata and a manifest. The collection's 475 modulation rows were re-audited: 100 target a destination the matrix has an input for and 85 are wireable in the default template (see `AUDIO-HELM.md` section 12). | Patch-browser search, banks/folders, delete, Save As, metadata display and `.helm` conversion. Faithful conversion first needs audible matrix targets for oscillator pitch/levels, cross-mod, resonance, LFO/formant/effect parameters, a live route contract, and `SynthPatch` metadata fields. A host-facing state contract is deferred with hosting. |
| Host formats (VST/AU/LV2/CLAP) | No plugin host. | Hosting is deferred by product decision; no host adapter work is planned in this line. |
| Interactive instrument and visual modulation feedback | The demo has the Audio page, a bounded output-tap spectrum, live modulation-source meters with source chips, matrix-row highlights and selected-voice envelope traces; the Helm-shaped page, visualisation inventory and widget plan are in [`AUDIO-HELM.md`](AUDIO-HELM.md). | Per-voice waveform and LFO traces, per-oscillator analysis and destination modulation overlays. |

The gaps are not all engine work. The preset browser, step-sequencer editor, arpeggiator,
pitch-bend control, MIDI/MPE parser, operating-system MIDI input adapter and selected-voice
envelope trace live in the reference application. A plugin GUI is deferred with hosting. The
engine's job is to make the voice and modulation semantics true and allocation-free first.

## 2. Design direction

The engine already has the right shape for a synthesizer: a prepared graph, stable node keys,
sample-accurate scheduled parameter events, bounded parameter targets, voice chains built as
ordinary nodes, and an output tap that leaves the callback untouched. The A7 direction is to
add **control-side voice policy** and **audio-rate modulation** without turning the engine
into a DAW or a plugin framework.

1. **One voice is an ordinary graph chain.** The caller builds `Signal → Envelope →
   ChannelStrip → …` with stable keys. A voice is an index plus the keys for its nodes. The
   allocator does not hide the graph and does not own device state.
2. **Voice policy is pure and bounded.** A `VoiceAllocator` maps note events to voice indices.
   It allocates nothing after construction, keeps a fixed voice table and returns plain values.
   `VoiceBuilder` builds the matching chains from a template, and `VoiceAtlas` turns an
   assignment into `ScheduledEvent`s for the gate and frequency of that voice's nodes.
3. **Modulation is an audio-rate signal.** An LFO is a generator node with ordinary channels and
   parameters. `ModulationMatrix` is a bounded node that sums source channels into target
   channels; target processors read those channels per sample and apply them to their base
   parameter. It is not a closure graph and it is not allocated on the audio thread.
4. **Voice-level state stays per voice.** Oscillator phase, filter state, envelope stage and
   LFO phase never leak between voices. Global LFOs are explicit separate nodes.
5. **Analysis stays on the control side.** The output tap and the spectrum remain a view of the
   master output. Per-voice envelope analysis reads the lock-free readback and is bounded on
   the control side; it is not FFT or waveform work in the callback.
6. **No unsafe and no new I/O.** The audio crates keep their MIT licence, `unsafe_code =
   "forbid"` and the layering audit. Oscillators, filters, LFOs and the allocator stay in
   `vn-audio`; device, file, host and effect adapters live in their own crates.

## 3. A7 slices

The slices are ordered so each exit condition is testable before the next one depends on it.
They do not reuse the suite's `M` milestones; A7 is an audio phase.

### A7.1 — voice allocation and note mapping (delivered)

Add a pure `poly` module to `vn-audio` with:

- `VoiceAllocator`: a fixed voice table with `note_on`, `note_off`, `all_off`, `reset`,
  `voice_state`, counts, a sustain pedal (`set_sustain`), mono/legato modes (`VoiceMode`) and
  `Portamento`. Allocation prefers a free voice, reuses the same note on retrigger, then steals
  the oldest released voice, then the oldest held voice. Velocity is clamped to `0..=1`; note
  numbers are MIDI-style `0..=127`. A pedal-held note keeps its voice until `set_sustain(false)`
  reports its release.
- `VoiceAssignment` and `VoiceRelease`: plain values naming the voice, note, velocity, whether a
  voice was stolen or retriggered, and whether a release was deferred by sustain.
- `note_to_hz` and `Portamento`: twelve-tone equal temperament at A4 = 440 Hz and a copyable
  one-pole frequency glide, with tests for A4, A3, C4, zero-time snapping and target recovery.
- No allocation in `note_on`, `note_off`, `all_off`, `set_sustain` or `Portamento::advance`;
  no I/O; no clock.

The allocator is the control-side half of polyphony. The A7.6 `VoiceAtlas` maps each assignment
to the voice's `GATE` and `FREQUENCY` parameters using the engine's existing `ScheduledEvent`
path. The demo's two test voices remain a test page; the engine gains the policy without
pretending the two-voice page is a 32-voice instrument.

**Exit.** Tests cover free-voice selection, retrigger, release and reuse, oldest released and
oldest held stealing, velocity clamp, note bounds, all-off, reset and frequency mapping. The
module allocates nothing after construction and does not appear in the pure-crate I/O audit.

### A7.2 — modulation sources: LFO (delivered)

Add an `Lfo` generator node to `vn-audio`:

- Thirteen waveform codes in Helm's order: sine, triangle, square, saw down, sawtooth, three/
  four/eight step, three/five/nine pyramid, sample-and-hold and smooth random.
- Rate in hertz with smoothing, depth in percent and an initial phase; the output is bipolar
  `-1..=1` scaled by depth and copied to every output channel. A reset event restarts phase
  and random state for the per-voice LFO's note-on.
- Fixed sample rate from `PrepareContext`, no allocation in `process`, sample-accurate
  parameter events and a reset that restores the starting phase.
- A deterministic seed for the random waveforms; no clock, no global state and no random
  device.

This is the first modulation source the A7.3 matrix routes. It is a node, so it can be placed
in a graph and analyzed with the existing output tap; `ModulationMatrix` consumes its channels
and a `VoiceTemplate` can give each voice its own matrix instance. `VoiceBuilder` adds up to
`MAX_SHARED_LFOS` (three) shared LFOs before the voices, each with its own live cutoff row in
the default template, and can add an optional per-voice LFO that resets on note-on. The Synth
page uses two shared LFOs plus that per-voice LFO and wires them into its nineteen-row matrix.
The page maps each LFO's Seconds/Tempo/Dotted/Triplets style to the node's hertz target using
the shared BPM; the two shared LFOs also choose Free, Retrigger or Sync to playhead, and the
retrigger/playhead resets are scheduled as note-time LFO reset events.

**Exit.** Tests cover waveform shapes, rate accuracy, depth scaling, phase offset, event
changes, reset and the no-allocation path. The node declares its parameters for generic
editors and readback.

### A7.3 — modulation matrix and per-voice routing (delivered)

`ModulationMatrix` is now an audio-rate node with a bounded row table:

- Sources are ordinary audio-rate channels. `VoiceSignal` provides velocity, key
  (`note / 127`), aftertouch and gate on four channels; `Lfo` and an `Envelope` fed by a DC
  signal can feed the matrix directly.
- Targets are the processors that now have an optional modulation input: `OscStack` frequency,
  `Filter` cutoff and Q, `Gain` amplitude, and `ChannelStrip` pan. The default law multiplies
  the base parameter by `2^(modulation * octaves)` and clamps the result; `Gain` also has a
  linear `0..=1` law used by the default velocity→amplitude row. The octave ranges are exported
  as constants. `Filter` also has a separate keytrack input (a MIDI note normalised by 127), so
  the default voice tracks its note without occupying a matrix row.
- A row has a source channel, target channel, signed depth and an inversion flag. Source and
  target are fixed when the row is added; the depth is live through parameter `id = row index`,
  with a negative value inverting the row. There are at most 19 rows, outputs are clamped to
  `-1..=1`, and the render path allocates nothing.
- The direct parameter event or target sets the base value; the matrix adds its contribution
  afterwards. This is the explicit precedence rule.
- `VoiceBuilder::build_with` accepts a `VoiceTemplate`, so each voice can own its own matrix and
  target chain. The graph order is the caller's; a matrix source must be added before the
  matrix, and the matrix before each target it drives.

The source/target tests cover an LFO-driven cutoff sweep, a velocity-driven gain with
inversion, an envelope-driven gain, Q modulation, pan modulation and a per-voice
velocity→pitch/cutoff routing template. The allocation guard runs the whole modulated voice
graph.

**Still open in A7.3:** each row's source and target are still fixed at build time; depth and
inversion are live and have descriptors. The Synth page now draws the 19-row matrix with source
chips, row highlights and live source meters, and `ModulationReadback` publishes the sources per
voice through atomic slots. Envelope-time targets now exist for the amplitude envelope and as
target constants and modulation inputs for all three envelopes. Aftertouch, mod wheel and the raw
pitch wheel are driven by the page and the MIDI router; MPE zone/timbre behavior remains open.
Source signals are used in their own units,
so a unipolar source such as velocity only pushes a target upward unless it is inverted or
combined with another row; the default `Gain` linear law is the one place a 0..1 source has a
built-in meaning.

### A7.4 — oscillator stack (oscillator parity delivered)

`OscStack` is now a generator node in `vn-audio` with the Helm-like machinery:

- Two full oscillators. The primary has a 15-voice unison bank with Helm's paired cents detune,
  stereo spread, harmonize (harmonic-series voices), transpose, fine tune and level. The second
  oscillator has its own waveform, frequency ratio, transpose, fine tune, level and
  unison/detune/spread/harmonize bank.
- Bidirectional sine cross modulation: each oscillator phase-modulates the other; one hundred
  percent is the Helm maximum of half a cycle of phase offset. Hard sync still wraps the second
  oscillator to the primary.
- A sub oscillator with a selectable waveform, level, phase-shuffle warp and one/two-octave
  choice. The shuffle is a normalized two-segment phase warp (depth zero is the unmodified
  wave), not a line-for-line copy of Helm's fixed-point phase fold.
- Helm-style output feedback with a signed amount and feedback transpose/tune, a one-period
  delay line, soft-clip saturation, pulse width, portamento and twelve periodic band-limited
  waveforms: sine, triangle, square, sawtooth, saw down, pulse, three/four/eight step and
  three/five/nine pyramid. The step shapes use per-edge PolyBLEP and the pyramids sum
  band-limited squares, matching Helm's waveform families.
- A seeded white-noise source with a level parameter and a deterministic per-channel xorshift
  state. The primary, second, sub and noise levels are all live `OscStack` parameters; the
  mixer is integrated rather than a separate node.
- A fixed array of phase and parameter state, smoothed continuous parameters, no allocation in
  `process`, and a bounded `-1..=1` output; the no-allocation guard runs a 15-voice, cross
  modulation, feedback, saturation and sync path.

Tests cover all twelve bounded waveforms, the three/four step levels, the sub-shuffle warp,
the deterministic seeded noise, the two sub-octave choices, both unison banks, harmonize,
per-oscillator transpose/tune/level, bidirectional cross modulation and the feedback loop's
amount/transpose/tune; the allocation guard runs the shuffled sub path. The harmonic-profile
test measures the fundamental, second and third harmonics and a non-harmonic alias bin for the
sine, saw, square and triangle at 44.1, 48 and 96 kHz and compares them with the expected
ratios. The remaining Helm oscillator surface is
per-voice phase reset/spread, exact fixed-point waveform tables, the `sqrt(1/n)` unison level
scaling and a full alias table for the step and pyramid families. The exit criteria remain:

**Exit.** Measurements show the expected harmonic/alias behaviour at 44.1, 48 and 96 kHz;
unison phase/level tests are deterministic; no allocation in the render path.

### A7.5 — filter expansions and envelopes (delivered)

`Filter` now has the Helm response surface: 12/24 dB low/high/band answers (codes 1..7),
12/24 dB low-band-high pass blends (8/9), low/band/high shelves (10/11/12), input drive,
invertible keyboard tracking, a dedicated filter-envelope depth in semitones (codes and
semitones as exported constants), and optional audio-rate cutoff/Q/keytrack/envelope inputs.
The 12 dB one-pole/biquad forms and their crossfade are unchanged; the blended 24 dB path
applies `tanh` between its two state-variable stages.

`Envelope` has delay, hold, attack, decay, sustain, release and curve on every voice's
amplitude, filter and modulation envelope, with seven audio-rate modulation inputs. The
filter envelope also feeds the filter's dedicated depth input, and the modulation envelope
feeds the matrix. Matrix targets cover the seven time parameters of all three envelopes;
the default acyclic template wires the amplitude envelope's inputs from velocity and the
modulation envelope and leaves the filter/modulation envelope times as sources-only because
they already feed the same matrix.

**Still open in A7.5:** the frequency-response helper reports the small-signal linear curve and
does not include drive, keytrack, envelope depth or the inter-stage tanh; shelf gain is an
explicit decibel parameter, not Helm's resonance-derived value; and Helm's drive is a
decibel-magnitude law while this engine keeps its percentage input soft clip.

**Exit.** Frequency-response tests cover each response, blend and shelf; the envelope
modulation inputs and per-voice filter sweep are sample-accurate; cutoff/Q smoothing and state
transfer still hold.

### A7.6 — voice builder and polyphonic graph policy (delivered)

`VoiceBuilder` builds N voice chains from one `VoiceTemplate` with stable keys, sums them
through one stereo `Mixer`, and adds the shared `DcBlocker`, an optional master filter and an
optional five-node effects chain. The builder adds up to `MAX_SHARED_LFOS` three shared LFOs
before the voices and can add a per-voice LFO, a modulation envelope, amplitude
envelope-time targets and a modulation-source readback. The default `SimpleVoice` template is
a per-voice `VoiceSignal` + shared/per-voice LFOs + optional envelopes + `ModulationMatrix` +
`OscStack` + amplitude `Envelope` + `Filter` + linear velocity `Gain` + `ChannelStrip`; row 0
maps velocity to gain and each shared LFO gets its own cutoff row at depth `0`, so the depth
parameters can bring them in without changing the default sound. With the filter and
modulation envelopes enabled, their cutoff rows follow the LFO rows and also start at depth
`0`; the amplitude envelope-time rows follow after those. The full template then appends
aftertouch→cutoff, aftertouch→gain, note→cutoff, gate→gain, velocity→decay,
aftertouch→attack, modulation envelope→release, raw pitch wheel→cutoff, mod wheel→cutoff,
random→cutoff and LFO 1→attack, reaching 19 rows. A custom
template can still add anything else. Each voice gets a `VoiceKeySpace` of 1,024 local keys,
so adding voices does not move the keys of existing voices.

`VoiceAtlas` exposes each voice's oscillator, amplitude envelope, optional filter/modulation
envelopes, optional per-voice LFO, optional signal, matrix, filter, gain, strip and output,
plus the shared mixer, DC and LFO keys. `note_on` produces the frequency, envelope gates,
per-voice LFO reset and velocity/note/gate events; a retrigger emits a same-frame
gate-off/gate-on pair for every envelope, which the engine applies in arrival order.
`note_off` respects a sustain deferral, `gate_off` is the explicit release for a pedal release
or panic, `aftertouch`, `mod_wheel` and `pitch_wheel` write their voice-signal channels, and
`pitch_bend` writes the scaled performance pitch-bend channel for the keyboard and the
MIDI/MPE router. The per-voice random retriggers on a gate-on and stays fixed until the next
one.

The tests cover stable keys, a 16-voice overlapping-note render, one voice matching the same
voice in a two-voice graph (no state leak), default velocity amplitude, each of the three
shared LFOs reaching the default filter cutoff, the per-voice LFO and modulation envelope
gating, envelope-time targets stretching the amplitude attack, the optional filter envelope
gating with the voice and reaching the cutoff, retrigger event order, sustain deferral, a
custom filter template, the existing plan-install retirement path, the full 19-row template and
its live source readback (including the mod-wheel, raw-pitch-wheel and random channels).

**Closed in this revision:** adjustable polyphony (1–32 over a prepared 32-voice plan), the
global velocity-track curve, portamento type, the LFO tempo-sync/retrigger controls and the
mod-wheel, raw-pitch-wheel and random matrix sources are implemented. **Still open in A7.6:**
note-priority policy beyond the simple mono/legato modes.
The master filter, effects chain, step sequencer, modulation-source readback, MIDI/MPE parser,
OS MIDI input adapter and pitch-bend path are delivered; the A5 transport clock remains open.
Hosting is deferred.

### A7.7 — effects, pattern and presets (effects and pattern delivered; application patch bank delivered; engine state open)

The five Helm-shaped effect nodes are delivered in `vn-audio`: `Distortion` (soft clip, hard
clip, linear fold, sine fold; drive and mix), `Delay` (time, feedback, mix and fractional
read), `Reverb` (damping, feedback, mix; eight combs and four all-pass stages per channel),
`Formant` (four parallel band-pass bands with an X/Y vowel morph) and `Stutter` (repeat rate,
resample rate and softness). They are ordinary stereo processors with fixed buffers prepared
off the audio thread, bypassed by default, with smooth bypass and parameter changes. Their
tails are declared (`Delay` and `Reverb` unbounded, `Stutter` bounded by its resample period,
`Distortion` memoryless and `Formant` filtered output unbounded). `VoiceBuilder::with_effects`
inserts them after the DC blocker, and `VoiceAtlas::effects` exposes their stable keys. The
allocation guard renders a full effects graph with readback.

The pattern half is delivered as `StepSequencer` (a shared generator node: 32 signed steps,
active-step count, tempo, steps/beat, smoothing, value and position readback, and a reset
trigger) and the pure `Arpeggiator` (held notes, five orders, up to four octaves,
deterministic random). The default full `VoiceBuilder` template adds the sequencer after the
effects and wires its output to the last matrix row; the page exposes an editable bar view and
a control-side arpeggiator clock. Both the page's step clock and arpeggiator choose
Seconds/Tempo/Dotted/Triplets and a free rate or synced division; the step node's tempo and
steps-per-beat ranges cover the dotted/triplet divisions, and the page schedules a reset for
the step sequencer's Retrigger/Sync-to-playhead modes. Delay time, stutter repeat and stutter
resample use the same selector.

The reference application has a versioned `SynthPatch` document and a JSON patch bank over the
Synth controls, matrix, effects, tempo, step pattern, arpeggiator, global filter controls and
pitch-bend range. That document is an application control document, not an engine graph
serialization: it does not persist node keys, processor state or host parameters, and the
engine still has no `GraphPlan` round-trip that refuses unknown keys.

**Exit.** Each effect has a bounded tail/latency declaration and bypass test, and the pattern
has value/position tests. The effects and pattern halves are covered by direct
bypass/behaviour tests and a full-graph allocation test. The application patch round-trip is
covered by the reference application's tests; the engine-level state document remains open.

### A7.8 — note input, MIDI/MPE and host (MIDI/MPE and OS input delivered; host deferred)

This is where A5 becomes concrete for the synth: MIDI note/velocity/aftertouch and MPE
timing. A7 supplies the notes/voices; A5 supplies the sample-accurate arrival. Plugin hosting
is deferred on request. The control-side half is delivered: `VoiceSignal` has a normalized
pitch-bend channel, `VoiceAtlas::pitch_bend` turns semitones into events, the page has a bend
wheel and a 0–48 semitone range, and `MidiParser`/`MidiMessage` decode MIDI 1.0 notes,
pressure, controllers, 14-bit pitch bend and running status while preserving channels. The
page routes channel 1 broadly and channels 2–16 as MPE member channels and accepts typed raw
bytes through the same parser/router. The reference application also lists the machine's MIDI
inputs and opens the selected port through `midir` 0.11.2 on its worker; the callback forwards
bytes to the frame, so the audio callback never parses MIDI. Hosting is deferred; no host
adapter exists in this line.

**Exit.** Note and aftertouch events land at the correct sample across block boundaries; the
parser and expression path are tested. The OS MIDI input adapter is wired and builds against
the device crate's ALSA link, but this review has no hardware MIDI capture. The plugin adapter
and host round-trip are deferred with hosting.

## 4. What is still a non-goal

A full synthesizer product with its preset browser, sequencer/arpeggiator UI, visual modulation
editor and installation/plugin GUI is an application or an adapter, not this crate. The engine
does not sandbox third-party processors, own a plugin marketplace, add a network path or open
a device. The pure MIT audio crates keep no I/O and no `unsafe`.

The reference application's Audio page is the first consumer of the engine, not the definition
of the synthesizer. Its two test voices remain a test page; `VoiceBuilder`, `VoiceAtlas` and
`ModulationMatrix` are the library machinery for a real polyphonic page, and the page's
analysis and control layout remain the proof surface.
