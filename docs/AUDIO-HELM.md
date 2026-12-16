# Audio — the Helm-shaped page and the path to Helm parity

**Status: 0.5.2 — H1 complete; H2 in progress; H3 complete; H4 input path delivered; host
deferred by product decision. Section 11 lists the remaining Helm work; a licensed CC-BY 4.0
seed collection of 268 Helm factory presets is under [`presets/helm`](../presets/helm/README.md),
and section 12 measures what converting those presets needs.**
The mockup is [`audio-helm.html`](mockups/audio-helm.html), with a rendered reference at
[`audio-helm.png`](mockups/audio-helm.png). The Synth tab now runs the real polyphonic voice
graph: the keyboard feeds the allocator, two shared mono LFOs and one per-voice LFO feed the
modulation matrix, three envelopes are editable per voice, and the filter has the Helm-style
responses, pass blend, shelves, drive, keytrack and envelope depth. The **Oscillators**, **Sub**,
**Mixer**, **Filter**, **Envelopes**, **LFOs**, **Modulation**, **Feedback**, **Effects**,
**Time/pattern**, **Presets**, **Input**, **Analysis**, **Voice policy**, **Tempo sync** and
**Modulation sources** comparison rows are closed with their parity notes below; the **Patch
browser** row records the remaining gap, and the **Host** row records the hosting deferral.
Modulation buttons/highlights, live source
meters, channel aftertouch, the five-node
effects chain, the editable step sequencer, the held-note arpeggiator, the local patch bank,
pitch-bend range, and a MIDI/MPE byte parser and channel router are wired on the page. The app
also lists and opens one selected operating-system MIDI input on its worker and feeds the bytes
through the same router. A selected voice's amplitude, filter and modulation envelope traces
are drawn from the lock-free readback. Per-voice waveform views and the H5 UX polish remain
open; VST/AU/LV2/CLAP hosting is deferred on request and is not planned in this line. The
engine gaps behind it are
the same ones tracked in [`AUDIO-SYNTH.md`](AUDIO-SYNTH.md). This note adds the front-end view:
what Helm's editor is
made of, which visualisations the page needs, which of them deserve custom widgets in pure
Rust, and the order that gets the vn-core voice the closest to Helm's instrument.

![Helm-shaped Audio page proposal](mockups/audio-helm.png)

## 1. What was studied

The reference is the public [mtytel/helm](https://github.com/mtytel/helm) repository at commit
`abdedd527e6e1cf86636f0f1e8a3e75b06ed166a` (2018-07-08), GPL-3.0. Only its behaviour and
layout were studied: section files, control names, window size, the visual components and the
controls each section exposes. No Helm source, skin, icon or font is copied into this
repository. The CC-BY 4.0 factory presets are collected separately under
[`presets/helm`](../presets/helm/README.md), with their per-file author and licence fields.
The mockup keeps the vn-core typography and draws the instrument in a neutral iron palette
closer to Helm's dense editor.

The files that grounded the study are the editor sections
(`src/editor_sections/full_interface.cpp`, `synthesis_interface.cpp` and the section files),
the editor components (`wave_viewer.cpp`, `filter_response.cpp`, `graphical_envelope.cpp`,
`oscilloscope.cpp`, `modulation_meter.cpp`, `modulation_button.cpp`, `xy_pad.cpp`, and
`midi_keyboard.cpp`) and the window constants in `src/common/helm_common.h`.

## 2. What Helm's editor is

Helm's default window is **992 × 734**. A 64-unit top bar holds the logo, patch selector,
volume, a small oscilloscope, BPM and the arpeggiator switch. Below it the editor is three
columns (320 / 320 / the rest); the third column is split into two subcolumns.

| Region | Helm sections |
| --- | --- |
| Left | OSCILLATORS, SUB, MIXER, AMPLITUDE ENVELOPE |
| Middle | FEEDBACK, FILTER, FILTER ENVELOPE |
| Right | MONO LFO 1, MONO LFO 2, POLY LFO, STEP SEQUENCER, STUTTER, FORMANT, MOD ENVELOPE, KEYBOARD MOD, DISTORTION, DELAY, REVERB, VOICE, DYNAMICS |
| Bottom | keyboard, voice/volume controls |

The sections are not a list of effects: they are the signal path, top to bottom. The
oscillators and sub feed the mixer; the filter and its envelope sit in the middle; the
feedback loop wraps the oscillators; the LFOs, envelopes and keyboard sources are the
modulation side; the effects are the master tail; the keyboard and voice policy are how a
note becomes that signal.

The controls and interactions that matter are:

- **Oscillators:** two oscillators with wave selectors and waveform viewers, transpose, tune,
  unison voices, unison detune, harmonize, and a cross-mod control.
- **Sub and mixer:** sub waveform, sub shuffle, sub octave, oscillator/sub/noise volumes.
- **Filter:** filter style, cutoff, resonance, filter blend, drive, envelope depth, keytrack,
  on/off, and a filter-response curve.
- **Envelopes:** amplitude, filter and modulation envelopes, drawn as ADSR graphs; the voice
  section adds polyphony, velocity tracking, legato and portamento.
- **LFOs:** two mono LFOs and one polyphonic LFO, each with its waveform drawn, rate, depth
  and phase; the modulation matrix and its mod buttons/highlights connect sources to targets,
  including aftertouch.
- **Feedback, effects and time:** feedback amount/transpose/tune; distortion, delay, reverb,
  formant and stutter; the step sequencer (steps, smoothing, tempo) and the arpeggiator
  (pattern, frequency, gate, octaves, tempo).
- **Top bar and bottom strip:** patch selector/browser, volume, BPM, arpeggiator switch, live
  oscilloscope, keyboard, peak/voice feedback.

Helm's visual vocabulary is compact: rotary knobs and selected horizontal sliders, a wave
viewer per oscillator, a filter-response curve, a graphical envelope, LFO waveform previews,
modulation meters and highlights, a top-bar oscilloscope, and a keyboard. The editor is
dense because every control is a visible part of the instrument.

## 3. What vn-core already has

The current engine is a real-time-safe voice core, larger than the current Audio page
exposes:

- `VoiceAllocator`: fixed-capacity notes, retrigger, stealing, sustain, mono/legato,
  portamento.
- `VoiceBuilder`/`VoiceAtlas`: stable-key per-voice graphs, note events, up to three shared
  LFOs, an optional per-voice LFO, optional filter and modulation envelopes and amplitude
  envelope-time targets, a shared mixer/DC blocker, an optional master filter, an optional
  five-node effects chain, an optional tempo-synced step sequencer and an optional
  modulation-source readback, with the default demo template using two shared LFOs plus one
  per-voice LFO and a 19-row matrix.
- `OscStack`: a 15-voice primary unison bank, a second oscillator with waveform, ratio,
  level, FM and hard sync, a sub oscillator with phase-shuffle, feedback with transpose and
  tune, saturation, pulse width, portamento and twelve periodic waveforms (including Helm's
  step and pyramid families).
- `Lfo` (thirteen waveforms in Helm's order, phase and note-reset), `ModulationMatrix`
  (19 rows, live signed depths, fixed source/target at build), `VoiceSignal` (velocity, key,
  aftertouch, gate, normalized performance pitch bend, mod wheel, raw pitch wheel and a
  per-voice random), `Envelope` (three per voice with
  delay/hold/curve and optional audio-rate time inputs), `Filter` (off/low/high/band/notch,
  12/24 dB blended pass responses, low/band/high shelves, one-pole/biquad forms, drive,
  keytrack, dedicated envelope depth and optional modulation inputs), `Gain`, `ChannelStrip`
  and the `Distortion`/`Delay`/`Reverb`/`Formant`/`Stutter` effects.
- `StepSequencer` (32 signed steps, num-steps, tempo, steps/beat, smoothing, reset, value and position
  readback) and `Arpeggiator` (held-note order, octaves and deterministic random), plus a pure
  `MidiParser`/`MidiMessage` that preserves channels and decodes notes, pressure, controllers
  and 14-bit pitch bend.
- `ModulationReadback` publishes the latest per-voice velocity, key, aftertouch, gate, LFO,
  amplitude-envelope, filter-envelope, modulation-envelope and step-sequencer values through
  atomic slots; the control side reads them without a lock and the render path performs no
  allocation. The amplitude-envelope slot is analysis-only: the default acyclic template does
  not route it into the matrix.
- The Synth page's per-voice analysis card selects one of the 32 voices and draws its
  amplitude, filter and modulation envelope histories from that readback. The history is
  bounded on the control side and sampled once per UI frame.
- The reference application keeps a versioned `SynthPatch` document and a JSON patch bank under
  its data folder; Save, list and Load use the page's Synth controls only, never graph keys or
  DSP state.
- The demo's Audio page has three tabs in 0.5.2 (Synth, Signal & mixer and Analysis), builds
  editors from the parameter descriptors, and uses the output tap for the spectrum. The Synth
  tab owns its own polyphonic prepared graph; switching between Synth and Signal & mixer is a
  control-side plan install, never work in the device callback.

The Helm-shaped **surface** now has something real behind every Synth section. The effects rack,
feedback controls, aftertouch, pitch bend, modulation source chips/highlights and live source
meters, editable step sequencer, arpeggiator, patch save/load, the channel-preserving MIDI/MPE
parser/router and the selected-voice envelope trace are wired, and the app opens a selected
operating-system MIDI input on its worker. Hosting is deferred; per-voice waveform/LFO views
and destination modulation overlays remain H5 work. The Voice policy and Tempo sync rows found
by the Helm audit are closed; the remaining audit gaps are listed in section 9.

## 4. What Helm has that vn-core does not

The engine detail is in [`AUDIO-SYNTH.md`](AUDIO-SYNTH.md); the front-end-facing gaps are:

| Area | Helm has | vn-core today | Status |
| --- | --- | --- | --- |
| Oscillators | Two full oscillators with per-oscillator unison/harmonize, cross mod, noise | Two `OscStack` oscillators, each with waveform, transpose, tune, unison/detune/spread, harmonize and level; bidirectional sine cross-modulation and a seeded noise source | (DONE) |
| Sub | Waveform, shuffle and an octave switch | Waveform, level, shuffle and a one/two octave choice | (DONE) |
| Mixer | Osc 1/2, sub and noise levels | Osc 1, oscillator 2, sub and noise levels are all live `OscStack` parameters. The mixer is integrated in the stack rather than a separate node; the four level controls are wired on the Synth page and tested | (DONE) |
| Filter | Several 12/24 dB low/high/band/shelf styles, blend, drive, keytrack, envelope depth | 12/24 dB low/high/band answers, low/band/high shelves, a 12/24 dB low-band-high pass blend, notch, one-pole/biquad forms, cutoff/Q/drive/keytrack (keytrack can invert), a dedicated filter-envelope depth in semitones with an audio-rate envelope input, and optional cutoff/Q/keytrack inputs | (DONE) |
| Envelopes | Amp, filter and mod ADSR envelopes with graphical editing; velocity is a modulation source (the pinned Helm source has no per-envelope delay/hold/curve) | Amplitude, filter and modulation envelopes per voice with delay/hold/curve and a linear ADSR; a draggable graphical editor; amplitude envelope-time targets wired to the matrix (velocity→attack and modulation envelope→decay by default), with seven time target constants and modulation inputs for every envelope; velocity is a matrix source | (DONE) |
| LFOs | Two mono and one poly LFO; retrigger and tempo controls in Helm | Two shared mono `Lfo` nodes plus one per-voice `Lfo` with a note reset; thirteen waveforms in Helm's order, wave/rate/depth/phase; each LFO has a Seconds/Tempo/Dotted/Triplets selector and the two shared LFOs choose Free, Retrigger or Sync to playhead, with reset/playhead events scheduled from the control side; the builder still permits up to three shared LFOs | (DONE) |
| Modulation | A full matrix, mod buttons/highlights, aftertouch, modulation meters | 19-row matrix with live signed depths; aftertouch, note, gate, mod wheel, raw pitch wheel and random sources; source chips highlight the matching rows and per-source meters read the live atomic control-side readback; aftertouch is sent to sounding voices; routes remain fixed at build | (DONE) |
| Modulation sources | Aftertouch, note, velocity, mod wheel, pitch wheel and random buttons | Aftertouch, note, velocity, gate, mod wheel, raw pitch wheel, per-voice random, LFOs, envelopes and the step sequencer are matrix sources; CC1 routes to the mod wheel; source chips and the readback cover the new sources | (DONE) |
| Feedback | Amount, transpose and tune | Helm-style one-period output feedback inside `OscStack`; a signed amount plus feedback transpose/tune that move the loop's delay pitch; all three knobs are on the Synth page | (DONE) |
| Effects | Distortion, delay, reverb, formant, stutter | Five master-tail nodes (distortion in four shapes, delay, reverb, four-band formant with an X/Y vowel morph, and stutter); all bypassed by default and wired on the Synth page. The algorithms are Helm-shaped, not literal ports | (DONE) |
| Time/pattern | Step sequencer and arpeggiator | A tempo-synced 32-step `StepSequencer` node feeds matrix row 19; the page edits the signed steps and exposes steps, smoothing, tempo, a Seconds/Tempo/Dotted/Triplets selector with a free rate or synced division, and a Free/Retrigger/Sync-to-playhead selector. A held-note `Arpeggiator` with up/down/up-down/as-played/random patterns, up to four octaves, gate, independent sync/tempo/free-rate and retrigger choices schedules notes through the allocator | (DONE) |
| Presets | Patch browser/save | A versioned `SynthPatch` captures the Synth controls, matrix, effects, tempo, step pattern, arpeggiator and global filter controls. A JSON bank under the application data folder backs Save, list and Load in a page strip | (DONE) |
| Patch browser | Search, bank/folder navigation, delete, Save As, author and patch info | Name field, Save, list and Load over the local bank. A licensed seed collection of 268 CC-BY 4.0 Helm factory patches, with a manifest and per-file author/license metadata, sits under `presets/helm`; search, folder navigation, delete, Save As, metadata display and the `.helm` import are still open | Partial |
| Input | Keyboard, MIDI/MPE, pitch bend range | Playable keyboard, channel aftertouch, pitch-bend wheel and a 0–48 semitone bend range; `OscStack` pitch bend reaches every voice through `VoiceSignal`. A pure MIDI 1.0 byte parser preserves channels, and the page routes channel 1 broadly and channels 2–16 as MPE member channels. The app lists and opens one operating-system MIDI input through `midir` on the worker and feeds its bytes through the same parser/router; typed raw bytes exercise that router too. No hardware MIDI capture is part of this review | (DONE) |
| Analysis | Top-bar oscilloscope, peak/voice meters, modulation meters | Output tap, spectrum, scoped output, voice/peak meter, live modulation-source meters and a selected-voice trace of the amplitude, filter and modulation envelopes. The trace samples the lock-free readback at UI-frame rate; Helm's per-voice waveform/LFO views remain open | (DONE) |
| Voice policy | Polyphony (1–32), velocity track, portamento type, legato | The prepared Synth graph holds 32 voices; Polyphony limits allocation to 1–32 (default 16), a global Vel track knob interpolates raw velocity from 1 (raw) to 0 (full level) at allocation, Porta type selects Off/Auto/On, and the allocator keeps poly/mono/legato, sustain, note velocity, a velocity→amplitude matrix row and pitch-bend range | (DONE) |
| Tempo sync | Independent tempo/sync/retrigger selectors for LFOs, sequencer, arpeggiator, delay and stutter | Each LFO, the step sequencer, arpeggiator, delay time, stutter repeat and stutter resample choose Seconds/Tempo/Dotted/Triplets with a free rate or one of Helm's twelve synced divisions; the shared LFOs, step sequencer and arpeggiator also expose Free/Retrigger/Sync-to-playhead choices. Transition from the old shared steps/beat timing is through the page's Tempo/default 1/16 division, which preserves the default 8 steps/s at 120 BPM | (DONE) |
| Host | VST/AU/LV2/CLAP | None | Deferred by product decision; no host adapter work is planned in this line |

The only open parity-table row is **Patch browser** (Partial); **Host** stays deferred. The
remaining work is inventoried in section 11; the closed rows above keep their parity notes
below.

## 5. Visualisations the page needs

| View | What it says | Data source | First phase | Custom widget? |
| --- | --- | --- | --- | --- |
| Oscillator wave view | The selected waveform, so a selector is not a name in a box | `OscWaveform` and the pulse width, on the UI thread | H1 | Yes (`WaveView`) |
| Filter response | Cutoff, resonance, response style, pass blend and shelf gain as a curve | Filter parameters; a pure response helper in the core | H1 | Yes (`FilterResponseView`) |
| Envelope graph | Draggable attack, decay, sustain and release handles; delay, hold and curve remain knob targets | Envelope parameters | H1 | Yes (`EnvelopeEditor`; `EnvelopeView` is the read-only graph) |
| LFO waveform | The selected LFO shape and its rate/phase | LFO parameters | H1 | Yes (`LfoView`) |
| Top-bar oscilloscope | The current output in the time domain | The existing bounded output tap | H1 | Yes (`ScopeView`) |
| Output spectrum | What the current Analysis tab already shows | `vn-audio-analysis` on the control side | H1 (reuse) | No; reuse `SpectrumChart` |
| Step sequencer | A pattern and which step is sounding | `StepSequencer` parameters and `StepPositionReadback` | H3 delivered | Yes (`StepSequencerEditor`; `StepSequencerView` is the read-only bar view) |
| Modulation matrix | Which source feeds which target and at what signed depth | `ModulationMatrix` rows and live depth readback | H1; 19 rows, live source selection and the expression sources delivered | Yes (`ModMatrixView`) |
| Voice/peak meter | Voices in use, peak level, clipping | Voice count and output tap | H2 | Yes, or a small `Meter` extension |
| Modulation meter/highlight | The current value of each modulation source; the selected source highlights its matrix rows | `ModulationReadback` control-side readback | H2; destination overlay still H5 | Yes (`ModMeterView`) |
| Per-voice envelope trace | The selected voice's amplitude, filter and modulation envelope over recent UI frames | `ModulationReadback::voice_value` sampled into `VoiceEnvelopeHistory` | H5 delivered for envelopes; waveform/LFO traces open | `WaveView` over the bounded history |
| Formant response / XY pad | A formant filter's vowel and position | Formant parameters | H3 node delivered; H5 pad | Yes (`FormantResponseView`, `XyPad`) |
| Patch browser | The selected patch and its save/browse state | The versioned `SynthPatch` JSON bank plus the licensed `presets/helm` seed collection | H3 basic strip and the collection started; search/banks/delete/import open | No; a card of text field, Save and patch chips built from existing widgets |

The first four views are cheap: they need only parameter snapshots and a pure drawing
function. The oscilloscope needs a bounded ring buffer and should reuse the output tap. The
matrix and modulation meters now share a bounded control-side source readback
(`ModulationReadback`): the render path writes atomics once per block, and the UI reads them
when it repaints. It is optional and fixed-size, never an unbounded write from the callback.

## 6. Do we need custom widgets in pure Rust?

**Yes, for the synth-specific drawing; no for the generic chrome.**

The existing kit already covers tabs, cards, chips, buttons, text fields, dropdowns, modals
and sliders. Reimplementing those would make the Audio page inconsistent with the rest of the
application. The missing pieces are the views that have no generic equivalent:

- `Knob` — the Helm rotary control: arc, pointer, drag/wheel/arrow-key, double-click reset,
  value label and accessible name. One widget serves every section.
- `WaveView` — draw a selected waveform from a pure `OscWaveform` preview function. It does
  not need the engine; only the parameter snapshot and pulse width.
- `FilterResponseView` — draw the magnitude response from filter parameters. Expose a pure
  response helper from `vn-audio` so the UI does not duplicate the coefficients.
- `EnvelopeView` / `EnvelopeEditor` — draw the ADSR from parameters; `EnvelopeEditor` makes
  the four ADSR handles draggable, while delay, hold and curve remain parameter knobs.
- `LfoView` — draw the selected LFO shape and rate.
- `ScopeView` — draw the output tap in the time domain.
- `StepSequencerView`/`StepSequencerEditor` — draw a pattern and its playhead; the editor writes
  signed steps back to the caller.
- `ModMatrixGrid` — rows with source/destination selectors, signed depth and a small depth
  bar. The generic table is not enough because the row is a routing control.
- `KeyboardView` — a playable keyboard that emits note-on/note-off for the page's
  allocator; it owns no DSP and returns only `KeyboardEvent` values.

All of these belong in `vn-ui`, drawn with `egui::Painter`/`Shape` in the same theme tokens as
the rest of the application. No shaders, no OpenGL, no browser runtime, no new dependency, no
asset files. That keeps the page portable, deterministic and testable with `vn-ui-test`.

A useful split:

- **Parameter-only views** (wave, filter response, envelope, LFO) are pure: given a small
  value snapshot, draw the same pixels every frame. They can be tested headlessly and reused
  by the Graph page.
- **Live views** (scope, meters, modulation highlights) are fed by bounded control-side
  buffers/taps. The audio callback must not allocate or wait on a UI lock; the existing
  bounded tap pattern is the model.
- **Generic controls** (buttons, selectors, tabs, cards, popovers) stay in the kit.
- **Interaction** is on the widget, but the widget returns a value/event; it does not reach
  into the engine. The page owns the parameter target and voice-event calls.

## 7. The plan

The order is deliberate: make the page truthful for what works, then close engine gaps in the
order the page can show them.

**H0 — this proposal.** The Helm study, the mockup, the visualisation inventory and the widget
list. No engine change.

**H1 — the surface over today's engine (complete).** Built the Helm-shaped page and the
parameter-only widgets (`Knob`, `WaveView`, `FilterResponseView`, `EnvelopeView`,
`EnvelopeEditor`, `LfoView`), plus `ScopeView` on the existing output tap and the existing
spectrum on the Analysis tab. The Synth tab runs the real polyphonic voice graph: oscillators,
sub, filter, three envelopes, shared and per-voice LFOs, the modulation matrix, voice
allocation and the playable `KeyboardView`. At H1 the sequencer, arpeggiator and presets were
visible but disabled and labelled; H3 has since made them live. Signal & mixer and Analysis
remain available.

**H2 — voice parity.** Second unison bank, per-oscillator unison/harmonize, noise source, sub
octave, filter styles/slopes/shelves with drive/keytrack, a filter envelope, multiple
envelopes with delay/hold/curve, a second and third LFO, and mono note-priority/velocity
details. Also the measured harmonic/alias tables and a per-voice control-side readback for
modulation and envelopes. **Delivered so far:** the listed voice parity, the harmonic/alias
measurements and the modulation-source readback; mono note-priority details, the
full step/pyramid alias table and per-voice envelope/waveform *views* remain.

**H3 — effects, presets and pattern (delivered).** Distortion, delay, reverb, formant and
stutter nodes; a versioned preset schema and patch browser; the step sequencer and arpeggiator
on the A5 clock. The page's disabled sections become real. The five effect nodes are in the
master tail, the local patch bank saves and loads the Synth controls, and a tempo-synced step
sequencer plus held-note arpeggiator are wired. The arpeggiator clock is the page's
control-side lookahead scheduler, not the A5 transport.

**H4 — input and host (MIDI/MPE input delivered; host deferred).** MIDI/MPE note input,
velocity/aftertouch, pitch bend and keyboard are delivered. The keyboard widget, playable
keys, channel aftertouch, pitch-bend wheel and range, a pure MIDI parser, channel/MPE routing
and the operating-system MIDI input adapter are live. Hosting (VST/AU/LV2/CLAP) is deferred on
request and is not planned in this line.

**H5 — instrument UX.** The remaining instrument UX: destination modulation overlays,
per-voice waveform/LFO views, formant response/XY pad, accessibility and the performance
budget for a dense 32-voice page; the core remains the source of truth for every control and
the page never becomes a second DSP. The basic source meters, row highlights and patch browser
landed with the Modulation and Presets rows, and the per-voice envelope trace landed with the
Analysis row. The Voice · Analysis card samples the lock-free readback; it is not a per-sample
oscilloscope.

**Acceptance for H1:** the page builds from parameter descriptors, writes real targets,
keeps `Engine::process` allocation-free, adds no dependency, renders in the headless harness,
and draws the same preview for the same values. **For H2–H4:** each engine slice keeps the
`no_alloc` guard, adds its rule tests and documentation, and its page section is enabled only
when the node exists.

## 8. H1 status in 0.5.2

H1 is complete in 0.5.2. The Synth surface is the real voice graph:

- `vn-audio` exposes pure, allocation-free preview helpers: `Waveform::preview`,
  `OscWaveform::preview`, `LfoWaveform::preview`, `filter_response_db` and
  `filter_response_db_with`. They are control-side drawings; the render path is unchanged.
  `VoiceBuilder` adds up to `MAX_SHARED_LFOS` (three) shared LFOs, an optional per-voice LFO,
  optional filter and modulation envelopes, optional amplitude envelope-time targets, an
  optional master filter, an optional five-node effects chain, an optional step sequencer and
  optional modulation-source readback after the DC blocker. It keeps the existing mixer/DC/LFO
  key layout stable.
- `vn-ui` has an `audio` feature with pure-Rust custom widgets: `Knob`, `WaveView`,
  `FilterResponseView`, `EnvelopeView`, `EnvelopeEditor`, `LfoView`, `ScopeView`,
  `StepSequencerView`, `StepSequencerEditor`, `ModMatrixView`, `ModMeterView`, `VoiceMeter` and
  the playable `KeyboardView` with its `KeyboardEvent`. They paint with
  `egui::Painter`/`Shape` and have headless tests; no new dependency, shader or browser path.
- The demo's Audio page opens on a **Synth** tab over its own 32-voice prepared graph:
  the keyboard drives a real `VoiceAllocator` and `VoiceAtlas`, two shared LFOs plus one
  per-voice LFO, three envelopes and the nineteen-row matrix are live controls; the step
  sequencer feeds row 19, the arpeggiator schedules held notes, and a local patch bank saves
  and loads the controls. The oscillator, envelope, per-voice filter and master effects
  controls broadcast to every voice, the modulation-source chips and meters read the live
  atomic readback, the Voice · Analysis card traces the selected voice's envelopes, aftertouch
  and pitch bend are sent to sounding voices, and the output scope/peak meter reads the
  bounded tap. The bottom row splits 50/50: Voice · Dynamics on the left and the keyboard on
  the right, with a Hold latch that shares the sustain state. The mockup gives each oscillator
  a narrower, taller wave viewer (with the four knobs in a 2×2 block beside it) and places the
  keyboard in the right half of that row with the Hold button in its toolbar.
  Switching tabs installs the matching prepared plan at a block boundary. Signal & mixer and
  Analysis remain available.
- The step-sequencer card is live, editable and feeds matrix row 19; the arpeggiator card owns
  held notes while enabled. The effects rack, patch strip and MIDI/MPE byte injector are live.
  The mockup was refined after the first slice: consistent rectangular cards, tighter control
  rows, a four-column Helm-proportioned instrument with the extra modulation source buttons
  and a Helm-factory patch header, and a compact vertical effects list instead of the larger
  knob grid.

H2 has started in 0.5.2. The delivered first slices are:

- Two shared mono LFOs plus one per-voice LFO in the Synth graph; thirteen waveforms in Helm's
  order, phase offset, deterministic random shapes and a per-voice note reset. The builder
  still supports up to three shared LFOs.
- A seeded white-noise source and a two-choice sub octave in `OscStack`.
- Envelope delay, hold and curve on the amplitude, filter and modulation envelopes, plus
  draggable ADSR editing in `EnvelopeEditor`.
- A per-voice filter envelope with a dedicated filter-envelope depth input, a per-voice
  modulation envelope, and matrix rows for both; the page exposes three envelopes.
- Amplitude envelope-time targets in the matrix: velocity→attack and modulation
  envelope→decay rows are wired in the Synth graph; all seven time parameters have target
  constants and audio-rate inputs. The filter and modulation envelopes are also matrix
  sources, so the default acyclic template cannot wire the same matrix back into their time
  inputs; a custom template can when they are not sources.
- 24 dB low/high/band filter answers, input drive and keyboard tracking (invertible), a 12/24
  dB low-band-high pass blend, low/band/high shelves with an explicit shelf gain, and a
  keytrack input fed by the voice's note channel.
- The second oscillator's own unison, detune and stereo-spread bank.
- Per-oscillator transpose (±48 semitones), fine tune (±100 cents) and harmonize, with
  Helm's paired detune distribution and harmonic-series ratios; bidirectional sine cross
  modulation; a primary oscillator level alongside the second oscillator, sub and noise
  levels. The four mixer levels live in `OscStack`; there is no separate mixer node, which is
  an architectural difference recorded in the comparison table.
- A measured harmonic/alias profile for the sine, saw, square and triangle at 44.1, 48 and
  96 kHz.
- The Helm-shaped feedback loop in `OscStack` with signed amount, transpose and fine tune,
  plus the Synth knobs for all three.
- A lock-free `ModulationReadback` for velocity, key, aftertouch, gate, shared and per-voice
  LFOs, and the filter and modulation envelopes; the page draws a source-selector strip,
  highlights matching matrix rows, and shows signed source meters. Channel aftertouch is sent
  to sounding voices and applied to the next note-on.
- The `Distortion`, `Delay`, `Reverb`, `Formant` and `Stutter` nodes behind a five-node
  master-tail chain; every node is bypassed by default, and the Synth page exposes each
  switch and its controls.
- A tempo-synced `StepSequencer` (32 signed steps, num-steps, tempo, steps/beat, smoothing,
  value and position readback, reset trigger) on matrix row 19, an editable
  `StepSequencerEditor`, and a held-note `Arpeggiator` with five orders, up to four octaves,
  gate, independent sync/tempo/free-rate/retrigger choices and control-side scheduling. The
  arp uses the allocated Synth voices and does not touch the audio callback. The page's tempo
  selectors map to the shared BPM or a free rate; the page schedules LFO/step reset events for
  retrigger and playhead alignment.
- A versioned `SynthPatch` and JSON patch bank in the reference application's data folder,
  with Save, list and Load in the Synth page; the document stores controls only.
- A pure MIDI 1.0 byte parser that preserves the channel and decodes note, pressure,
  controller and 14-bit pitch bend messages, plus a MIDI input selector that opens the
  selected operating-system port through `midir` on the worker. The page routes channel 1
  broadly, member channels 2–16 per held note, exposes pitch-bend range and keeps a raw-byte
  injector.

The remaining H2 work is mono note-priority details and the full step/pyramid alias table.
Per-voice waveform/LFO views and destination overlays remain H5, along with a hardware MIDI
capture. Hosting is deferred on request. Helm was used as a behavioural reference only; no Helm
source, skin or asset is copied into the MIT audio crates.

### Parity notes for the DONE rows

- **Oscillators:** Helm's harmonize flag adds the unison voice index to the detune ratio, so
  voices 0..n play the harmonic series with the paired detune still applied; the reference
  implementation does the same. Its detune slot formula and ±100-cent clamp are reproduced.
  Helm scales unison by `sqrt(1 / voices)`; this engine normalises by `1 / voices`, which
  keeps the existing zero-detune equality test and is a deliberate level difference. The
  waveform set includes Helm's twelve families with floating-point band-limiting rather than
  Helm's fixed-point tables.
- **Sub:** waveform, level, shuffle and the two octave choices are in `OscStack`; its
  frequency follows the note base, not the oscillator transposition. That is an explicit
  implementation choice recorded here.
- **Mixer:** all four levels exist as live parameters and are tested. The mixing is inside
  `OscStack`, not a separate node; per-level modulation is through parameter events, not a
  matrix target.
- **Filter:** Helm selects a style (12 dB, 24 dB or shelf) and a shelf choice as separate
  parameters; this engine encodes the response in `FILTER_TYPE` (codes 8 and 9 are the 12/24 dB
  low-band-high blend, 10/11/12 are the low, band and high shelves), with `BLEND` and
  `SHELF_GAIN` as their live controls. Helm's shelf gain is derived from the resonance knob
  (mapped to -24..+24 dB); this engine exposes shelf gain directly in decibels and leaves Q to
  the pass responses. Helm's drive is a -12..+20 dB magnitude with a soft clip, and its 24 dB
  path applies a quick tanh between stages; this engine keeps its 0..100% input soft clip for
  the original responses and applies `tanh` between the two stages of the blended 24 dB path.
  Helm's `filter_on` is represented by the Off response. Keytrack spans -100..+100% like Helm's
  -1..1; envelope depth is the dedicated -128..+128 semitone input. The response helper reports
  the small-signal linear curve and deliberately excludes drive, keytrack, envelope depth and
  the inter-stage tanh. Notch and the one-pole/biquad form choice are vn-core extras.
- **Envelopes:** the pinned Helm source has attack, decay, sustain and release for the
  amplitude, filter and modulation envelopes; it does not have per-envelope delay, hold or
  curve, and velocity is a modulation source rather than an envelope stage. (The earlier
  wording of this row overstated Helm's envelope.) This engine keeps delay/hold/curve as
  per-envelope parameters and adds a draggable ADSR view, audio-rate time inputs for all seven
  parameters, and velocity and modulation-envelope time rows. Helm's envelope times are also
  poly-modulation targets; this engine exposes target constants and inputs for all three
  envelopes, but the default template wires only the amplitude envelope's time inputs. The
  filter and modulation envelopes are themselves matrix sources, and a graph cannot read and
  write the same node without a cycle; a custom template can wire those time inputs when the
  envelope is not also a matrix source.
- **LFOs:** Helm has two mono and one poly LFO with thirteen waveform codes; this engine uses
  the same order (eleven periodic shapes, sample-and-hold and smooth random), but the periodic
  shapes are floating-point and the random source is a deterministic xorshift rather than
  Helm's `rand()`. Helm's LFO has retrigger and tempo-sync controls and no phase-offset
  parameter; this engine has a phase offset and a reset trigger, and its per-voice LFO resets
  on note-on. The page maps each LFO's sync style to hertz and schedules the shared LFOs'
  Free/Retrigger/Sync-to-playhead reset choices.
- **Modulation:** the default Synth template wires 19 rows: velocity→gain, one cutoff row per
  shared LFO and the per-voice LFO, the filter and modulation envelopes→cutoff, velocity→amp
  attack, modulation envelope→amp decay, aftertouch→cutoff, aftertouch→gain, note→cutoff,
  gate→gain, velocity→amp decay, aftertouch→amp attack, modulation envelope→amp release, the raw
  pitch wheel, mod wheel and per-voice random→cutoff, and LFO 1→amp attack or the step
  sequencer→cutoff. Source/target pairs remain fixed at build; only the signed depths are
  live. Helm's mod buttons select a source and overlay a slider on each destination; this page
  uses source chips that highlight matching rows plus live source meters, while the
  destination overlay remains H5. Aftertouch comes from the page's knob and channel 1 MIDI;
  the mod wheel from CC1; the raw pitch wheel is separate from the scaled performance bend.
- **Feedback:** Helm wraps the oscillator sum in a one-period delay tuned by note transpose
  and tune, with a signed amount. `OscStack` now does the same internally with a bounded ring
  buffer and `FEEDBACK_TRANSPOSE`/`FEEDBACK_TUNE`; the old phase-feedback use of `FEEDBACK` is
  replaced by this delayed loop. The delay follows the note after portamento and before
  frequency modulation. Helm clears its feedback memory on its note reset; this engine clears
  it on `Processor::reset`, not on every note-on.
- **Effects:** the chain is a master tail after the DC blocker, ordered distortion, delay,
  reverb, formant, stutter. Helm's master chain is distortion→delay→DC→reverb and it places
  formant and stutter per voice before the amplitude envelope, so this is a placement
  difference as well as an algorithm difference. Distortion implements Helm's four shapes
  with a decibel drive and wet/dry mix. Delay uses time in milliseconds and a feedback amount
  with a linear interpolation read; the page converts its Seconds/Tempo/Dotted/Triplets selector
  into milliseconds. Reverb is a Schroeder/Freeverb-style
  8-comb, 4-all-pass network with its own tunings, not Helm's tables. Formant is four parallel
  band-pass bands with an X/Y A/O/I/E bilinear vowel morph and this crate's own vowel table.
  Stutter captures at the repeat rate and loops until the resample boundary; its parameters
  are Repeat rate, Resample and Softness, each with a Seconds/Tempo/Dotted/Triplets selector on
  the page. Every node starts bypassed and
  smooths its bypass, so adding the chain does not change the default sound.
- **Analysis:** the top-bar scope, output spectrum, voice/peak meter, modulation-source meters
  and selected-voice envelope traces are live. The envelope trace reads the amplitude, filter
  and modulation levels from `ModulationReadback` once per UI frame and keeps 96 samples on the
  control side; it is block-rate history, not a per-sample waveform. The amplitude envelope
  readback slot is analysis-only and does not add a matrix source. Per-voice waveform and
  per-voice LFO traces remain open.
- **Time/pattern:** the step sequencer is a shared generator node with 32 signed steps, a
  tempo in BPM, steps per beat, an active-step count, millisecond smoothing, a reset trigger and
  a position readback; its value enters the matrix as the last row. The page exposes
  Seconds/Tempo/Dotted/Triplets, free or synced divisions and Free/Retrigger/Sync-to-playhead;
  the underlying engine node keeps plain BPM and steps/beat, while the control side converts
  the division (and schedules the reset). The arpeggiator keeps Helm's
  up/down/up-down/as-played/random orders and octave range, with a deterministic xorshift for
  random, and has its own sync/tempo/free-rate and retrigger selectors. Its clock is the page's
  control-side lookahead scheduler (scheduled events, not a sample-accurate audio-rate arp
  node), so an extreme rate or a stalled UI can be late; the step sequencer itself is
  sample-rate.
- **Presets:** this is vn-core's own versioned JSON `SynthPatch` bank under the application data
  folder, not Helm's `.helm` patch format. The browser saves, lists and loads; it does not read
  Helm factory patches. The document stores controls, not graph keys or DSP state.
- **Input:** the MIDI parser is a pure byte-stream parser and the MPE handling is channel
  preservation plus per-voice routing on channels 2–16. Channel 1 applies bend/pressure broadly;
  the pitch-bend range is a page control in `0..48` semitones. The reference application opens
  the selected operating-system input through `midir` on its worker; the callback forwards raw
  bytes and the frame parses them, so no MIDI code runs in the audio callback. No hardware MIDI
  capture is part of this review, no MIDI RPN is parsed, and MPE timbre (CC 74), zone
  configuration and pitch-bend sensitivity messages are not implemented. The raw-byte injector
  uses the same parser and router as the port adapter.

### Audit notes from the Helm components

- Helm's wave viewer draws the selected shape with a grid and a live phase/amplitude marker;
  the current `WaveView` preview is the static shape, and the marker belongs with the
  per-voice readback.
- Helm's graphical envelope has draggable attack/decay/sustain/release handles. `EnvelopeEditor`
  now provides those handles on the Synth tab; `EnvelopeView` remains the read-only graph used
  elsewhere. Delay, hold and curve are parameter knobs rather than drawn segments.
- Helm's filter response fills the area under the curve. The current `FilterResponseView`
  draws the line, cutoff marker and grid; the fill is a visual polish item.
- Helm's modulation UX is not a table: it selects a modulation source button, overlays a
  modulation slider on each destination, and draws a modulation meter/highlight on the
  control. The page now has the source chips, row highlights and live source meters; it still
  draws the matrix as a table rather than overlaying sliders on destinations, which remains
  H5 work.

## 9. Helm gap audit (2026-12-16)

This audit re-read the pinned Helm `helm_common.cpp`, `helm_engine.cpp`, the editor sections and
the patch browser. It separates what the comparison table already tracked from gaps that were
not in the table at all. The reference is used for behaviour only; its source and assets are
not copied.

| Area | Helm behaviour | vn-core status | Gap |
| --- | --- | --- | --- |
| Polyphony | `polyphony` is a 1–32 control | The Synth graph prepares 32 voices; the allocator's active limit is 1–32 and defaults to 16 | Closed in this revision |
| Velocity response | `velocity_track` scales the voice's response to velocity | A global `Vel track` control interpolates raw velocity from 1 to 0 and is applied when the allocator takes the note; the matrix velocity source remains available | Closed in this revision (applied at allocation) |
| Portamento | `portamento` time plus `portamento_type` (off/auto/on) | Portamento time plus Off/Auto/On gating on active/legato notes | Closed in this revision |
| Modulation sources | Aftertouch, note, velocity, mod wheel, pitch wheel and random buttons | Aftertouch, note, velocity, gate, LFOs, envelopes, the step sequencer, mod wheel (CC1), raw pitch wheel and per-voice random are matrix sources; the source readback and chips include them | Closed in this revision |
| LFO timing | Per-LFO `sync`, `tempo` and `retrigger` selectors | Each LFO has Seconds/Tempo/Dotted/Triplets mapping; the two shared LFOs expose Free/Retrigger/Sync-to-playhead and resets are scheduled as events | Closed in this revision |
| Pattern timing | Independent step/arp `sync`, `tempo`, `frequency` and `retrigger` selectors | The page gives step and arp independent sync/tempo/free-rate choices and retrigger; the step node has a reset trigger and wide-enough ranges for dotted/triplet divisions | Closed in this revision |
| Effect timing | `delay_sync`/`delay_tempo`; `stutter_sync`, `stutter_tempo`, `stutter_resample_sync` and `stutter_resample_tempo` | Delay time and stutter repeat/resample rates each select Seconds/Tempo/Dotted/Triplets and convert the shared BPM to the node's units | Closed in this revision |
| Formant editing | `formant_x`/`formant_y` plus a per-band formant tuner with cutoff, resonance, gain and response | Four-band formant with X/Y knobs and toggle | The per-band tuner and response/XY pad are missing |
| Patch browser | Search, bank/folder browsing, `Save Patch As`, delete, author and patch-info/license fields | Name field, Save, list and Load through the local JSON bank; 268 CC-BY 4.0 Helm factory patches collected under `presets/helm` with attribution and a manifest | Search, banks/folders, delete, metadata display and the `Save As` flow are missing; the Helm files are not yet imported |
| Patch format | Helm `.helm` patches and its factory patch folders | Versioned vn-core JSON `SynthPatch` bank; 268 raw `.helm` files are now collected as a licensed seed set | Helm patch files are not yet read or written |
| Per-voice analysis | Per-voice waveform/envelope/LFO views | Selected-voice amplitude/filter/modulation envelope histories | Per-voice waveform and per-voice LFO traces remain; the envelope trace is delivered |
| Modulation editing | Destination overlays and live matrix source/target routing in the editor | Fixed 19-row source/target pairs with live signed depths, chips and meters | Destination overlays and live source/target editing remain |
| Voice-status views | Per-voice activity, envelope and waveform feedback | Voice meter, allocator voice selection and selected-voice envelope status | Per-voice waveform/status display remains |
| Filter bypass | A `filter_on` button separate from the filter response | Filter type `Off` is the bypass equivalent | No separate switch; behaviour is equivalent |
| Deprecated Helm parameters | `filter_saturation` and `osc_mix` are marked deprecated in Helm's parameter table | Not implemented | Intentionally not chased; they are deprecated in the reference |

The **Analysis** row is closed for the per-voice envelope trace. The **Voice policy**,
**Tempo sync** and **Modulation sources** rows are closed in this revision: polyphony is
prepared once and limited live, velocity track, portamento type and the
LFO/step/arp/delay/stutter timing selectors are wired, and the mod wheel (CC1), raw pitch
wheel and per-voice random have live matrix channels, source chips and readback. The audit
deliberately does not claim a per-voice waveform trace, which remains H5.
**Hosting** is deferred on request and is not an open gap to schedule.

## 10. What this does not do

- It does not copy Helm's skin, icons, fonts or source. The mockup is an original
  composition using the vn-core design system and the feature vocabulary above. It collects
  only the CC-BY 4.0 factory presets, with their author and licence fields preserved; the
  GPL presets and the Helm code stay outside this repository.
- It does not build a browser UI. The page is the native egui application; the HTML file is a
  design reference.
- It does not make the Audio page a second engine. Previews are drawn from snapshots; live
  views use bounded control-side taps; the render path stays pure.
- It does not promise every Helm control in H1. The step sequencer, arpeggiator and preset
  sections were visibly disabled at H1 and are live now that their engine slices landed; a
  false knob is worse than a labelled gap. The OS MIDI input adapter is live; the host formats
  are deferred by product decision and are not drawn as working controls.

The engine plan stays in [`AUDIO-SYNTH.md`](AUDIO-SYNTH.md). The current page and its
contract stay in [`AUDIO-UI.md`](AUDIO-UI.md). This note is the reference for the next UI
slices and for the mockup review.

## 11. Remaining Helm work after 0.5.2

The comparison table and the audit above are the current state. The following is the work
that still needs behavioural reverse engineering or implementation. Every item keeps the
engine contract: no `unsafe`, and no allocation, lock, log or block on the render path.
Control-side work may allocate; Helm remains a behavioural reference. No Helm source, skin,
font or GPL preset is copied. The CC-BY 4.0 factory preset seed collection in
[`presets/helm`](../presets/helm/README.md) preserves its attribution and licence fields.

| Area | What remains | Where it belongs | First slice |
| --- | --- | --- | --- |
| Modulation editing | Destination overlays and live source/target routing. The 19 rows are fixed at build; only signed depths are live. This is also the first blocker for faithful factory-preset conversion (section 12) | `ModulationMatrix` and the Synth page | Settle a live row-routing contract first, then add overlay controls |
| Patch browser | Search, bank/folder navigation, delete, Save As, author/license and patch-info metadata; importing the collected Helm files | `host/patches` and the patch strip | Extend the versioned JSON bank with metadata, search, folders, delete and Save As; convert the collected CC-BY presets next |
| Formant editing | A per-band tuner (cutoff, resonance, gain, response) and an XY pad. The node has an X/Y vowel macro today | `Formant` and the effects card | Add per-band parameters and readback, then the pad |
| Per-voice analysis | Per-voice oscillator waveform and LFO traces. The current trace is envelope-only | analysis readback slots and Voice · Analysis | Add bounded analysis-only channels, keeping the render path allocation-free |
| MPE / RPN | MPE zone/timbre configuration and RPN bend-range messages. Channel-preserving MPE and a page bend range exist | MIDI parser/router and the worker | Implement the parser/configuration rules, then collect hardware evidence |
| A5 transport | A sample-accurate musical transport and an audio-rate arpeggiator node. The arp and the sync conversions are control-side | engine transport/clock and a clocked arp node | Define the transport contract before adding more timing features |
| `.helm` patches | Helm patch-format read/write. The reference application's bank is vn-core JSON only; 268 CC-BY 4.0 `.helm` files are collected under `presets/helm` with a manifest | host patch adapter | Reverse the format as data and convert the supported fields into `SynthPatch`; section 12 measures why route support must land first; GPL presets stay out |
| Voice refinements | Live velocity-track updates on already-sounding voices (currently allocation-time), the exact Helm Auto-portamento condition, and mono note-priority details | allocator/voice signal and the Synth page | Small policy/control slices with focused tests |
| Alias evidence | A complete step/pyramid harmonic/alias table. The current measurements cover sine, saw, square and triangle | `vn-audio` tests and docs | A measurement-only slice; no DSP change expected |
| Effects structure | Helm's exact effect algorithms and its per-voice formant/stutter placement. The current chain is a Helm-shaped master tail | DSP and the voice template | Decide whether to break the master-tail design; the parity table's DONE claim is behavioural, not byte-identical |
| Hosting | VST/AU/LV2/CLAP | a new host adapter | Deferred by product decision; not scheduled |
| Deliberately not chased | Filter bypass is already the filter's Off type; `filter_saturation` and `osc_mix` are deprecated in Helm | — | No action planned |

The remaining rows mean the listed feature is not yet reproduced, not that the rest of the
synth is unverified. The **Patch browser** table row stays Partial until its listed work lands;
**Host** stays deferred. Hardware capture and a long device run are evidence gaps rather than
missing DSP, and the A5 transport is an architecture slice that bounds the arpeggiator and
playhead claims.

## 12. Preset readiness — a re-audit of the Helm factory collection (2026-12-16)

The 268 CC-BY 4.0 `.helm` files under `presets/helm` are a seed collection, not yet a factory
bank. This re-audit read every file and asked the question that decides whether a faithful
conversion is possible today: can the 19-row Synth matrix express the routes the patches
actually use?

### 12.1 What the collection contains

| Measure | Count |
| --- | ---: |
| Patches in the collection | 268 |
| Patches with at least one modulation row | 206 |
| Modulation rows across the collection | 475 |
| Patches with no modulation rows | 62 |
| Largest number of rows in one patch | 8 |

The row capacity is **not** the blocker: every factory patch uses at most eight rows, and the
app exposes nineteen. The small patch count with no routes is not a lack of depth either —
most of the collection's character is in its modulation routes.

The Helm routes use these destinations most often:

| Helm destination | Rows | In vn-core's matrix today |
| --- | ---: | --- |
| `cutoff` | 89 | yes (target wired in the default template) |
| `osc_1_transpose` | 40 | no |
| `osc_1_tune` | 36 | no |
| `osc_2_transpose` | 32 | no |
| `osc_2_tune` | 28 | no |
| `cross_modulation` | 27 | no |
| `osc_1_volume` | 26 | no |
| `noise_volume` | 18 | no |
| `osc_2_volume` | 16 | no |
| `sub_volume` | 14 | no |
| `formant_y`, `formant_x` | 21 | no |
| `resonance` | 13 | no (the filter has a Q input, but no matrix target) |
| `mono_lfo_2_amplitude` | 11 | no |
| `fil_sustain` | 9 | an envelope-time target exists, but the default template cannot wire it while the filter envelope is a matrix source |
| `delay_frequency` | 7 | no |
| `osc_feedback_amount` | 7 | no |

Only **100 of 475 rows (21%)** target a destination the engine's matrix has any input for
(cutoff and the filter/modulation envelope times). Of those, 96 pair with a source the default
template has and four use `amp_envelope`, which is an analysis-only readback and not a matrix
source. The 96 split into 85 cutoff rows that are directly wireable and 11 filter-envelope
time rows that would close a cycle in the default acyclic template while the filter envelope
is itself a matrix source. Measured by patch:

- **33 patches** have every modulation row expressible in the default Synth graph (cutoff
  rows only, with an available source).
- **173 patches** need at least one route the default graph cannot express.
- **62 patches** have no routes at all.

So 95 patches (33 with cutoff routes and 62 with none) have no route the default graph cannot
express, while 173 would lose or approximate their defining routes. Converting all 268 and
calling the result "the Helm factory bank" would be misleading: the audio character of most
patches lives in oscillator pitch, level, cross-modulation, filter resonance and formant
routes the matrix cannot yet target.

### 12.2 Value conversion, when the routes exist

The direct controls also need a conversion table. Helm stores internal values, not the
display units the vn-core `SynthPatch` uses. The pinned `helm_common.cpp` parameter table
gives the ranges and skew for each field; the conversions that matter are:

| Helm field | Helm storage | vn-core `SynthPatch` |
| --- | --- | --- |
| `cutoff` | 28–127, in MIDI semitones | hertz: `440 × 2^((v − 69) / 12)` (`93.72` becomes about 2.4 kHz) |
| `amp_attack`/`decay`/`release`, `fil_*`, `mod_*` | seconds, 0–4 | milliseconds, ×1000 |
| `amp_sustain`, `fil_sustain`, `mod_sustain` | 0–1 | percent, ×100 |
| `resonance` | 0–1 | the filter's Q, through Helm's own resonance-to-Q mapping |
| `osc_*_tune`, `osc_feedback_tune` | −1–1 | cents, ×100 |
| `osc_1_unison_detune`, `osc_2_unison_detune` | cents, 0–100 | cents, direct |
| `osc_1_volume`, `osc_2_volume`, `sub_volume`, `noise_volume`, `volume` | 0–1 (quadratic display) | percent in the app's control unit |
| `cross_modulation` | 0–0.5 | percent: the display multiplier is 200 |
| `osc_feedback_amount` | −1–1 | percent, ×100 |
| `keytrack`, `velocity_track` | −1–1 | percent, ×100 |
| `filter_blend` | 0–2 | the app's blend percentage |
| `filter_drive` | −12–+20 dB | the app's drive percentage / soft-clip input |
| LFO/delay/step/stutter frequencies | exponential, −7–6 (or the field's own range) | hertz, `2^v` where that field's table says exponential |
| `sync` | 0–3 | Seconds/Tempo/Dotted/Triplets, direct |
| `tempo` | 0–11 | the twelve synced divisions, direct order |
| `portamento` | −9–−1 s/oct (exponential) | milliseconds, through the same exponential mapping |

The modulation *amounts* are in each destination's natural unit (for example a cutoff row in
semitones), so the matrix depth scaling for each target has to be settled with the target's
input range. A converter that copies the numbers without these tables would produce valid
JSON and wrong sound.

### 12.3 What the patches need before conversion

1. **Audible modulation inputs per target** — oscillator 1/2 transpose and tune, oscillator,
   sub and noise levels, cross-modulation, oscillator feedback amount/transpose/tune, filter
   resonance and filter-envelope depth, LFO rate/amplitude/waveform, formant X/Y, delay
   frequency/feedback, distortion drive, arpeggiator/step parameters and portamento. The filter
   already has an optional Q input; it is simply not a matrix target today.
2. **A live route contract** — a patch-level list of `(source, target, depth)` that a prepared
   template can build, with a plan change installed at a block boundary when the route set
   changes. The current `SynthPatch` stores only nineteen depths against fixed routes.
3. **`amp_envelope` as a source without a cycle** — Helm uses it in 12 rows. Today it is an
   analysis-only readback; wiring it as a source would close a cycle with the amplitude
   envelope-time targets unless the template handles that case explicitly.
4. **Metadata on the patch** — `SynthPatch` currently carries only `name`; the CC-BY 4.0
   collection requires `author`, `license`, `folder_name` and `source`/`synth_version` to
   survive conversion. The bank and browser need those fields before an imported preset can
   be shown with attribution.
5. **The importer itself** — a pure parser/converter with the value table above, an explicit
   report for any field or route it cannot express (never a silent drop), and tests that every
   file in the collection parses, converts, and round-trips through the documented mapping.
6. **Row capacity** — 8 rows maximum per factory patch means the current 19-row capacity is
   enough; no engine change is needed for that. A user-created patch could still exhaust it,
   so the converter should report overflow instead of truncating.

### 12.4 Recommended order

1. Add the highest-frequency targets first as a coherent voice slice (oscillator pitch and
   level, cross-mod, resonance, noise/sub levels) and make their routes live in the matrix.
2. Extend `SynthPatch` with metadata and a dynamic route list; rebuild/install the template at
   a block boundary when routes change.
3. Write the `.helm` importer with the parameter table in 12.2 and a conversion report.
4. Convert the 268 CC-BY presets into a shipped factory bank, with folders, search and author
   attribution; validate that all 268 parse and that the 173 currently-partial patches report
   only routes the engine still lacks.

The target remains the Helm factory sound, not byte-identical DSP. The collection's licence and
attribution fields travel with every converted patch. Until steps 1–3 land, the honest preset
examples are the patches the current controls can express (the 95 shape-expressible ones), and
the mockup's factory patch header is a design reference, not a claim that the 268 presets play
as shipped.
