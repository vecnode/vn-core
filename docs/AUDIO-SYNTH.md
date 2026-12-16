# Audio A7 — from a signal engine to a polyphonic synthesizer core

**Status (2026-12-16, development line after 0.4.9).** `vn-audio` is a pure, real-time,
allocation-free signal engine with a small reference node set. It is not yet a full
synthesizer engine. A7.1 (voice allocation with sustain, mono/legato and `Portamento`), A7.2
(the LFO generator) and the first A7.4 oscillator stack (`OscStack`) are delivered on the
development line; the modulation matrix, filter/envelope expansions, voice builder, effects,
presets and the MIDI/host path are planned. This note records what Helm has
([`mtytel/helm`](https://github.com/mtytel/helm)) that the engine does not, what the first A7
slices add in pure safe real-time Rust, and what deliberately stays outside the engine.

The contract and the earlier phases are in [`AUDIO.md`](AUDIO.md). The A5 plan (MIDI,
transport and host adapters) is unchanged; A7 supplies the voice and modulation primitives
that A5 and a plugin host can feed.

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
| 32-voice polyphony and note stealing | `VoiceAllocator` has a fixed table, note on/off, retrigger, released-before-held stealing, sustain pedal, mono/legato modes and `Portamento`; the demo still builds two fixed voices. | Turning an assignment into per-voice gate/frequency events and a voice builder; a stable voice identity in a graph template. |
| Note input, velocity, aftertouch | No note event type; parameters and scheduled parameter events only. MIDI is A5. | Note events with velocity, per-note frequency and release, polyphonic aftertouch and MPE routing. |
| Dual oscillators, sub oscillator with shuffle waveshaping, unison, detune | `Signal` supplies ten calibration waveforms; `OscStack` now has a 15-voice unison bank with detune/spread, a second oscillator with FM and hard sync, a half-frequency sub oscillator, feedback, saturation, pulse width and six periodic waveforms. | Sub-oscillator shuffle waveshaping, per-bank dual-oscillator unison, more than six periodic shapes, and the full Helm oscillator surface. |
| 12/24 dB low/band/high filters and shelves | `Filter` with off/low-pass/high-pass/band-pass/notch, one-pole and topology-preserving biquad forms; cutoff/Q smoothing. | 4-pole or slope-blended responses, low/high shelves, per-voice filter modulation and a filter envelope path. |
| Several ADSR envelopes | One linear ADSR `Envelope` per voice, gate parameter and smoothed ranges. | Multiple envelopes, velocity/delay/hold stages, per-voice routing and curve control. |
| 2 mono + 1 poly LFO, mod matrix, aftertouch sources | No LFO and no modulation routing. Parameters move only through control targets. | Audio-rate modulation sources, a bounded modulation matrix, depth/inversion, per-voice source evaluation and a sample-accurate application point. |
| Effects: formant, stutter, delay, distortion, reverb | The engine is dry; the device tap and the spectrum are the only analysis. | Effect nodes or a separate effects crate, wet/dry and lookahead where required. |
| Step sequencer and arpeggiator | No transport or sequence clock. | Sequence/clock primitives (A5) and an arpeggiator policy on the control side. |
| Presets and a plugin-hostable state | `GraphPlan`, parameter targets and readback exist; there is no patch document. | A versioned preset/state schema and mapping between stable node keys and voice parameters. |
| Host formats (VST/AU/LV2/CLAP) | No plugin host. CLAP is the first target in A5. | The host adapter, ABI boundary and host state/latency contract. |
| Interactive instrument and visual modulation feedback | The demo has the Audio page and a bounded output-tap spectrum. | Per-voice/per-oscillator analysis, voice activity, envelope/LFO displays and modulation visualisation. |

The gaps are not all engine work. A preset browser, a step sequencer UI, an arpeggiator UI and
a plugin GUI belong to an application or a separate adapter crate. The engine's job is to make
the voice and modulation semantics true and allocation-free first.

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
   A caller can turn an assignment into `ScheduledEvent`s for the gate and frequency of that
   voice's nodes.
3. **Modulation is an audio-rate signal.** An LFO is a generator node with ordinary channels and
   parameters. A modulation matrix, when added, is a tiny routing value that sums source
   signals into a target parameter at a sample-accurate application point. It is not a closure
   graph and it is not allocated on the audio thread.
4. **Voice-level state stays per voice.** Oscillator phase, filter state, envelope stage and
   LFO phase never leak between voices. Global LFOs are explicit separate nodes.
5. **Analysis stays on the control side.** The output tap and the spectrum remain a view of the
   master output; per-voice analysis, if added, is another bounded control-side tap, not FFT
   work in the callback.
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

The allocator is the control-side half of polyphony. A later voice builder can map each
assignment to the voice's `GATE` and `FREQUENCY` parameters using the engine's existing
`ScheduledEvent` path. The demo's two test voices are unchanged in this slice; the engine gains
the policy without pretending the two-voice page is a 32-voice instrument.

**Exit.** Tests cover free-voice selection, retrigger, release and reuse, oldest released and
oldest held stealing, velocity clamp, note bounds, all-off, reset and frequency mapping. The
module allocates nothing after construction and does not appear in the pure-crate I/O audit.

### A7.2 — modulation sources: LFO (delivered)

Add an `Lfo` generator node to `vn-audio`:

- Sine, triangle, square, sawtooth and deterministic sample-and-hold waveforms.
- Rate in hertz with smoothing, depth in percent and an initial phase; the output is bipolar
  `-1..=1` scaled by depth and copied to every output channel.
- Fixed sample rate from `PrepareContext`, no allocation in `process`, sample-accurate
  parameter events and a reset that restores the starting phase.
- A deterministic seed for sample-and-hold; no clock, no global state and no random device.

This is the first modulation source the future matrix can route. It is a node, so it can
already be placed in a graph and analyzed with the existing output tap; the matrix and
per-voice routing are A7.3.

**Exit.** Tests cover waveform shapes, rate accuracy, depth scaling, phase offset, event
changes, reset and the no-allocation path. The node declares its parameters for generic
editors and readback.

### A7.3 — modulation matrix and per-voice routing

Add a small, fixed-capacity modulation layer:

- Sources: voice velocity, note/key, aftertouch, envelope values and LFO outputs.
- Targets: oscillator frequency, filter cutoff/Q, amplitude, pan, envelope times and future
  oscillator parameters.
- Bounded rows with source, target, depth and optional inversion; no allocation after prepare.
- Sample-accurate application at the same frame as parameter events; explicit precedence
  between a direct parameter target and a modulation row.

**Exit.** A graph with one LFO and one filter shows a deterministic cutoff sweep measured at the
output; source/target tests cover velocity and envelope sources, depth and inversion. The
callback allocation guard still passes.

### A7.4 — oscillator stack (first slice delivered)

`OscStack` is now a generator node in `vn-audio` with the Helm-like machinery:

- A 15-voice unison bank with cents detune and stereo spread (channels 0/1; other channels use
  the centre).
- A second oscillator with its own waveform, frequency ratio and level; it phase-modulates the
  primary bank as FM and hard-syncs to the primary wrap.
- A half-frequency sub oscillator with a selectable waveform and level.
- Output feedback, soft-clip saturation, pulse width, portamento and six periodic band-limited
  waveforms (sine, triangle, square, sawtooth, saw down and pulse).
- A fixed array of phase and parameter state, smoothed continuous parameters, no allocation in
  `process`, and a bounded `-1..=1` output; the no-allocation guard runs a 15-voice, FM,
  feedback, saturation and sync path.

The remaining Helm oscillator surface is the sub-oscillator shuffle waveshaping, a second
unison bank, more than six periodic shapes, per-voice phase reset/spread and measured
harmonic/alias tables at 44.1, 48 and 96 kHz. The exit criteria remain:

**Exit.** Measurements show the expected harmonic/alias behaviour at 44.1, 48 and 96 kHz;
unison phase/level tests are deterministic; no allocation in the render path.

### A7.5 — filter expansions and envelopes

Extend `Filter` or add bounded filter nodes for 4-pole/slope-blended low/band/high and low/high
shelves, and add envelope stages needed by a synth (velocity, delay, hold, optional curves).
The filter cutoff must accept a modulation signal when A7.3 lands.

**Exit.** Frequency response tests cover each response and slope; a per-voice filter sweep is
sample-accurate; the cutoff/Q smoothing and state transfer still hold.

### A7.6 — voice builder and polyphonic graph policy

Add a small control-side builder that constructs N voice chains from one template with stable
keys, connects them to the existing mixer and master chain, and exposes the mapping from a
`VoiceAllocator` assignment to the voice's nodes. The allocator's mono/legato, sustain,
portamento and voice-steal policy is already explicit; the builder connects it to the graph's
`GATE`/`FREQUENCY` events.

**Exit.** A 16-voice offline render plays overlapping notes without state leakage between
voices; voice steal/retrigger is observable at the sample level; the graph install path still
returns retired plans and does not allocate in the callback.

### A7.7 — effects and presets

Effects (drive/saturation, delay, reverb, chorus, formant, stutter) as bounded processors or a
separate effects crate; a versioned preset document over the stable keys and parameter values.

**Exit.** Each effect has a bounded tail/latency declaration and bypass test; a preset round
trips through the engine and refuses unknown keys rather than silently dropping them.

### A7.8 — note input, MIDI/MPE and host

This is where A5 becomes concrete for the synth: MIDI note/velocity/aftertouch and MPE
timing, then a CLAP host adapter. A7 supplies the notes/voices; A5 supplies the sample-accurate
arrival and host glue.

**Exit.** Note and aftertouch events land at the correct sample across block boundaries; a host
round-trip preserves parameters, state, latency and voices; the plugin adapter stays a separate
crate and no SDK becomes a `vn-audio` dependency.

## 4. What is still a non-goal

A full synthesizer product with its preset browser, sequencer/arpeggiator UI, visual modulation
editor and installation/plugin GUI is an application or an adapter, not this crate. The engine
does not sandbox third-party processors, own a plugin marketplace, add a network path or open
a device. The pure MIT audio crates keep no I/O and no `unsafe`.

The reference application's Audio page is the first consumer of the engine, not the definition
of the synthesizer. Its two test voices stay a test until the voice builder and modulation
slices are delivered; the page's analysis and control layout are already the proof surface for
the new primitives.
