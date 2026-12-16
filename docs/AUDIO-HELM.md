# Audio — the Helm-shaped page and the path to Helm parity

**Status: H1 complete; H2 in progress.** The mockup is
[`audio-helm.html`](mockups/audio-helm.html), with a rendered reference at
[`audio-helm.png`](mockups/audio-helm.png). The Synth tab now runs the real polyphonic voice
graph: the keyboard feeds the allocator, three shared LFOs feed the modulation matrix, and the
per-voice filter and envelopes are live. The step sequencer and effects cards remain labelled
previews until their engine slices land. H2–H5 remain the plan. The engine gaps behind it are
the same ones tracked in [`AUDIO-SYNTH.md`](AUDIO-SYNTH.md). This note adds the front-end view:
what Helm's editor is
made of, which visualisations the page needs, which of them deserve custom widgets in pure
Rust, and the order that gets the vn-core voice the closest to Helm's instrument.

![Helm-shaped Audio page proposal](mockups/audio-helm.png)

## 1. What was studied

The reference is the public [mtytel/helm](https://github.com/mtytel/helm) repository at commit
`abdedd527e6e1cf86636f0f1e8a3e75b06ed166a` (2018-07-08), GPL-3.0. Only its behaviour and
layout were studied: section files, control names, window size, the visual components and the
controls each section exposes. No Helm source, skin, icon, font or other asset is copied into
this repository. The mockup keeps the vn-core palette and typography and is drawn from the
feature list below.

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
- `VoiceBuilder`/`VoiceAtlas`: stable-key per-voice graphs, note events and a shared LFO in
  the default template.
- `OscStack`: a 15-voice primary unison bank, a second oscillator with waveform, ratio,
  level, FM and hard sync, a sub oscillator with phase-shuffle, feedback, saturation, pulse
  width, portamento and twelve periodic waveforms (including Helm's step and pyramid
  families).
- `Lfo`, `ModulationMatrix` (16 rows, live signed depths, fixed source/target at build),
  `VoiceSignal` (velocity, key, aftertouch, gate), `Envelope`, `Filter` (off/low/high/band/
  notch, one-pole and biquad), `Gain` and `ChannelStrip`.
- The demo's Audio page has three tabs on `dev` (Synth, Signal & mixer and Analysis), builds
  editors from the parameter descriptors, and uses the output tap for the spectrum. The Synth
  tab owns its own polyphonic prepared graph; switching between Synth and Signal & mixer is a
  control-side plan install, never work in the device callback.

The page is therefore ready for a Helm-shaped **surface** before every Helm feature exists:
the oscillator, sub, filter, envelope, LFO, voice and matrix controls already have something
real behind them. Effects, the step sequencer, the arpeggiator, presets and the patch browser
do not; those sections should be visible and clearly disabled until their engine slices land,
rather than pretending to be wired.

## 4. What Helm has that vn-core does not

The engine detail is in [`AUDIO-SYNTH.md`](AUDIO-SYNTH.md); the front-end-facing gaps are:

| Area | Helm has | vn-core today |
| --- | --- | --- |
| Oscillators | Two full oscillators with per-oscillator unison/harmonize, cross mod, noise | One `OscStack`: a primary unison bank, a second oscillator with waveform/ratio/level/FM/sync, and a seeded noise source; no second unison bank, no harmonize, no per-oscillator transpose/tune in the graph |
| Sub | Waveform, shuffle and an octave switch | Waveform, level, shuffle and a one/two octave choice |
| Mixer | Osc 1/2, sub and noise levels | Oscillator/sub/noise levels inside `OscStack`; no separate mixer node |
| Filter | Several 12/24 dB low/high/band/shelf styles, blend, drive, keytrack, envelope depth | Low/high/band/notch plus 24 dB low/high/band answers, one-pole/biquad forms, cutoff/Q/drive/keytrack and optional audio-rate cutoff/Q/keytrack inputs, and an optional per-voice filter envelope; no shelves or slope blend |
| Envelopes | Amp, filter and mod envelopes with graphical editing; velocity/delay/hold/curve | Amplitude and optional filter envelope per voice with delay/hold/curve and a linear ADSR; no mod envelope or envelope-time targets |
| LFOs | Two mono and one poly LFO, with phase | Up to three shared `Lfo` nodes with wave/rate/depth/phase; no per-voice LFO |
| Modulation | A full matrix, mod buttons/highlights, aftertouch, modulation meters | 16-row matrix with live signed depth; the default voice template uses a velocity row, one cutoff row per shared LFO and a filter-envelope row; source/target fixed at build; `VoiceSignal` includes aftertouch; no modulation UI or live source meters |
| Feedback | Amount, transpose and tune | An output-feedback amount in `OscStack`; no separate feedback oscillator controls |
| Effects | Distortion, delay, reverb, formant, stutter | None; the engine is dry |
| Time/pattern | Step sequencer and arpeggiator | None; transport belongs to A5 |
| Presets | Patch browser/save | Parameter targets and readback exist; no patch document or browser |
| Input | Keyboard, MIDI/MPE, pitch bend range | No note-event type or input path; A5 |
| Analysis | Top-bar oscilloscope, peak/voice meters, modulation meters | Output tap and spectrum; no oscilloscope, voice meter or modulation readback |
| Host | VST/AU/LV2/CLAP | None; CLAP is the first A5 host target |

## 5. Visualisations the page needs

| View | What it says | Data source | First phase | Custom widget? |
| --- | --- | --- | --- | --- |
| Oscillator wave view | The selected waveform, so a selector is not a name in a box | `OscWaveform` and the pulse width, on the UI thread | H1 | Yes (`WaveView`) |
| Filter response | Cutoff, resonance, slope and drive as a curve | Filter parameters; a pure response helper in the core | H1 | Yes (`FilterResponseView`) |
| Envelope graph | Attack, decay, sustain, release — and later delay/hold/curve | Envelope parameters | H1 | Yes (`EnvelopeView`) |
| LFO waveform | The selected LFO shape and its rate/phase | LFO parameters | H1 | Yes (`LfoView`) |
| Top-bar oscilloscope | The current output in the time domain | The existing bounded output tap | H1 | Yes (`ScopeView`) |
| Output spectrum | What the current two-tab page already shows | `vn-audio-analysis` on the control side | H1 (reuse) | No; reuse `SpectrumChart` |
| Step sequencer | A pattern and which step is sounding | A future clock/pattern source | H3 | Yes (`StepSequencerView`) |
| Modulation matrix | Which source feeds which target and at what signed depth | `ModulationMatrix` rows and live depth readback | H1; live sources H5 | Yes (`ModMatrixGrid`) |
| Voice/peak meter | Voices in use, peak level, clipping | Voice count and output tap | H2 | Yes, or a small `Meter` extension |
| Modulation meter/highlight | The current value of each modulation source, drawn on the control it moves | A future per-voice control-side readback | H5 | Yes (`ModulationMeter`) |
| Formant response / XY pad | A formant filter's vowel and position | Future formant node parameters | H3 node; H5 pad | Yes (`FormantResponseView`, `XyPad`) |
| Patch browser | The selected patch and its save/browse state | Future versioned preset document | H3 | No; a modal/list page built from existing widgets |

The first four views are cheap: they need only parameter snapshots and a pure drawing
function. The oscilloscope needs a bounded ring buffer and should reuse the output tap. The
matrix and modulation meters are different: the engine has the row depths but not a published
per-voice source readback. That readback is a control-side feature, not something the audio
callback should write to UI memory in an unbounded way.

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
- `EnvelopeView` — draw the ADSR and the later delay/hold/curve segments from parameters.
- `LfoView` — draw the selected LFO shape and rate.
- `ScopeView` — draw the output tap in the time domain.
- `StepSequencerView` — draw a future pattern/step cursor.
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
parameter-only widgets (`Knob`, `WaveView`, `FilterResponseView`, `EnvelopeView`, `LfoView`),
plus `ScopeView` on the existing output tap and the existing spectrum on the Analysis tab.
The Synth tab runs the real polyphonic voice graph: oscillators, sub, filter, amplitude
envelope, three shared LFOs, the modulation matrix, voice allocation and the playable
`KeyboardView`. Sections without engine support (effects, sequencer, arpeggiator, presets)
remain visible but disabled and labelled. Signal & mixer and Analysis remain available.

**H2 — voice parity.** Second unison bank, per-oscillator unison/harmonize, noise source, sub
octave, filter styles/slopes/shelves with drive/keytrack, a filter envelope, multiple
envelopes with delay/hold/curve, a second and third LFO, and mono note-priority/velocity
details. Also the measured harmonic/alias tables and a per-voice control-side readback for
modulation and envelopes.

**H3 — effects, presets and pattern.** Distortion, delay, reverb, formant and stutter nodes;
a versioned preset schema and patch browser; the step sequencer and arpeggiator on the A5
clock. The page's disabled sections become real.

**H4 — input and host.** MIDI/MPE note input, velocity/aftertouch, pitch bend, keyboard, and
CLAP (with the other host formats after it). The keyboard widget and the top-bar voice/peak
display stop being mockups.

**H5 — instrument UX.** Live modulation meters/highlights, per-voice envelope/LFO views,
formant response/XY pad, preset browsing, accessibility and the performance budget for a
dense 32-voice page; the core remains the source of truth for every control and the page
never becomes a second DSP.

**Acceptance for H1:** the page builds from parameter descriptors, writes real targets,
keeps `Engine::process` allocation-free, adds no dependency, renders in the headless harness,
and draws the same preview for the same values. **For H2–H4:** each engine slice keeps the
`no_alloc` guard, adds its rule tests and documentation, and its page section is enabled only
when the node exists.

## 8. H1 status on the development line

H1 is complete on `dev` after 0.5.1. The Synth surface is the real voice graph:

- `vn-audio` now exposes pure, allocation-free preview helpers: `Waveform::preview`,
  `OscWaveform::preview`, `LfoWaveform::preview` and `filter_response_db`. They are
  control-side drawings; the render path is unchanged. `VoiceBuilder` adds up to
  `MAX_SHARED_LFOS` (three) shared LFOs and an optional master filter after the DC blocker,
  keeps the existing mixer/DC/LFO key layout stable, and gives the default voice template one
  live cutoff row per shared LFO.
- `vn-ui` has an `audio` feature with pure-Rust custom widgets: `Knob`, `WaveView`,
  `FilterResponseView`, `EnvelopeView`, `LfoView`, `ScopeView`, `StepSequencerView`,
  `ModMatrixView`, `VoiceMeter` and the playable `KeyboardView` with its `KeyboardEvent`.
  They paint with `egui::Painter`/`Shape` and have headless tests; no new dependency, shader
  or browser path.
- The demo's Audio page opens on a **Synth** tab over its own 16-voice prepared graph:
  the keyboard drives a real `VoiceAllocator` and `VoiceAtlas`, three shared LFO nodes and
  the four-row matrix are live controls, the oscillator, envelope and per-voice filter
  controls broadcast to every voice, and the output scope/peak meter reads the bounded tap.
  Switching tabs installs the matching prepared plan at a block boundary. Signal & mixer and
  Analysis remain available.
- The step-sequencer and effects cards are explicitly previews until their engine nodes land.
  The mockup was refined after the first slice: consistent rectangular cards, tighter
  control rows, and a single compact five-cell effects rack instead of the large two-by-two
  knob grid.

H2 has started on `dev`. The delivered first slices are:

- Three shared LFOs (the builder limit), each with a live cutoff matrix row.
- A seeded white-noise source and a two-choice sub octave in `OscStack`.
- Envelope delay, hold and curve on both the amplitude and filter envelopes.
- An optional per-voice filter envelope, gated with the note and routed as the last matrix
  source (row 5 on the Synth page, starting at depth `0`).
- 24 dB low/high/band filter answers, input drive and keyboard tracking, with a keytrack
  input fed by the voice's note channel.
- The second oscillator's own unison, detune and stereo-spread bank.
- A measured harmonic/alias profile for the sine, saw, square and triangle at 44.1, 48 and
  96 kHz.

The remaining H2 work is harmonize, filter shelves and slope blending, mono
note-priority/velocity details, the full step/pyramid alias table and per-voice readback.
The plan in section 7 is unchanged.

### Audit notes from the Helm components

- Helm's wave viewer draws the selected shape with a grid and a live phase/amplitude marker;
  the current `WaveView` preview is the static shape, and the marker belongs with the
  per-voice readback.
- Helm's graphical envelope has draggable attack/decay/sustain/release handles. `EnvelopeView`
  is a read-only graph for H1; handle editing is the next interaction.
- Helm's filter response fills the area under the curve. The current `FilterResponseView`
  draws the line, cutoff marker and grid; the fill is a visual polish item.
- Helm's modulation UX is not a table: it selects a modulation source button, overlays a
  modulation slider on each destination, and draws a modulation meter/highlight on the
  control. The page's matrix card is an overview over the engine's 16-row matrix; the
  destination overlay is H5 work.

## 9. What this does not do

- It does not copy Helm's skin, icons, fonts, presets or source. The mockup is an original
  composition using the vn-core design system and the feature vocabulary above.
- It does not build a browser UI. The page is the native egui application; the HTML file is a
  design reference.
- It does not make the Audio page a second engine. Previews are drawn from snapshots; live
  views use bounded control-side taps; the render path stays pure.
- It does not promise every Helm control in H1. Sections without a node stay visibly disabled
  until their engine slice lands; a false knob is worse than a labelled gap.

The engine plan stays in [`AUDIO-SYNTH.md`](AUDIO-SYNTH.md). The current page and its
contract stay in [`AUDIO-UI.md`](AUDIO-UI.md). This note is the reference for the next UI
slices and for the mockup review.
