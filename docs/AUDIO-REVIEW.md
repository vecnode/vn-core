# Audio review — H1 Synth wiring, the H2 voice-parity slices and the H3/input follow-ups

**Status (2026-12-16).** Review of the 0.5.2 work on `dev`: the H1 Synth wiring commits
`bde946a`, `55f2e71` and `fa17693`, the oscillator/sub/mixer parity change `5818a7d`, and the
change that closes the **Filter**, **Envelopes** and **LFOs** rows in
[`AUDIO-HELM.md`](AUDIO-HELM.md). The review checks the engine contract, the behavioural Helm
comparison and the repository gate. It is **not** a recorded hardware row and it is not a
listening or perceptual test. **Follow-ups:** section 6 covers the modulation, feedback and
effects change; section 7 covers the time/pattern, presets and input change; section 8 covers
the per-voice analysis, panel revision and Helm gap audit. They supersede the open items called
out below.

## 1. Scope

The reviewed changes are:

- `VoiceBuilder` gained up to three shared LFOs, an optional master filter, an optional
  per-voice LFO, optional filter and modulation envelopes, and amplitude envelope-time
  targets. The default local template used by the demo now carries two shared LFOs, one
  per-voice LFO, three envelopes and an eight-row matrix (sixteen rows after the follow-up).
- `Envelope` gained seven audio-rate modulation inputs (attack, decay, sustain, release,
  delay, hold, curve) alongside delay, hold and curve parameters. `Filter` gained 12/24 dB
  low-band-high blends, low/band/high shelves, pass blend, shelf gain, a dedicated envelope
  depth and an envelope input, and its keytrack can invert.
- `Lfo` gained Helm's thirteen waveform codes, a reset parameter and deterministic
  sample-and-hold / smooth-random state; the random source does not use a clock or device.
- `vn-ui::audio` gained the draggable `EnvelopeEditor` and a richer `FilterResponseView`;
  `vn-core-demo`'s Synth tab uses the three-envelope editor, shows the expanded filter
  controls and wires the per-voice LFO and modulation envelope.
- The demo's Synth tab owns a 32-voice prepared plan whose allocation limit is 1–32 (default
  16). The keyboard drives the real
  `VoiceAllocator`/`VoiceAtlas`; the Synth and Signal & mixer tabs install their matching
  prepared plan at a block boundary; Analysis keeps the running graph.
- The old documentation was reconciled with this state: [`AUDIO.md`](AUDIO.md),
  [`ARCHITECTURE.md`](ARCHITECTURE.md), [`MODULES.md`](MODULES.md),
  [`AUDIO-CONFORMANCE.md`](AUDIO-CONFORMANCE.md), [`AUDIO-SYNTH.md`](AUDIO-SYNTH.md),
  [`AUDIO-UI.md`](AUDIO-UI.md), [`PLAN.md`](PLAN.md), [`TESTS.md`](TESTS.md), [`UI.md`](UI.md)
  and the README. The test inventory and README count facts were recounted from the actual
  test list and run logs, not estimated.

## 2. What was checked

- **Real-time contract.** The new render paths use fixed arrays or preallocated storage and
  no allocation, lock, log, clock or I/O appears in `process`; the `no_alloc` binary still runs
  the oscillator, voice and modulated-graph paths under the allocation guard. No `unsafe` was
  introduced and the pure-crate audits pass.
- **Voice and event semantics.** Allocator assignment, retrigger, sustain deferral/release,
  mono/legato, note-off, panic and the scheduled frame lead are covered by the engine tests and
  the demo's headless allocator tests. The demo schedules note events ahead of the rendered
  frame so they remain future events when the callback drains the queue.
- **Modulation semantics.** The default Synth matrix rows were checked for stable indices:
  row 0 velocity→gain; rows 1–2 shared LFOs→cutoff; row 3 per-voice LFO→cutoff; rows 4–5
  filter and modulation envelopes→cutoff; row 6 velocity→amplitude attack; row 7 modulation
  envelope→amplitude decay. A negative depth inverts a row; all rows are live targets
  broadcast to every voice.
- **Filter behaviour against Helm.** The reference behaviour was read from Helm's public
  source at the pinned commit as a behavioural comparison only. The response codes cover the
  12/24 dB low/high/band answers, blended pass responses and low/band/high shelves; cutoff,
  Q, drive, keytrack, pass blend, shelf gain and envelope depth are tested. The shelf gain is
  explicit in decibels here while Helm derives it from its resonance control; the drive law
  and inter-stage saturation are recorded differences.
- **Envelope behaviour against Helm.** Delay, hold, curve, the three per-voice envelopes, the
  dedicated filter envelope depth, and the amplitude envelope-time targets are covered by
  rule tests. Helm's pinned source is ADSR-only per envelope; velocity is a modulation source
  in both implementations. The acyclic default template deliberately does not wire the
  filter and modulation envelope times back from their own matrix sources.
- **LFO behaviour against Helm.** The thirteen waveform codes, phase, rate/depth smoothing,
  deterministic random state, reset parameter, per-voice note reset and waveform crossfade are
  tested. The oscillator stack's twelve periodic waveforms were not changed by this slice.
- **UI wiring.** Headless tests cover the three tabs, the Synth controls, the matrix (later
  sixteen rows), the three envelope editors, the keyboard press/release event path, the
  allocator state, the synth plan render, the previews and narrow-width fit. The UI remains a
  consumer of parameters and events; it does not duplicate the DSP.

## 3. Verification

- `cargo xtask ci` passes (fmt, clippy with warnings denied, tests, docs and the four audits).
- `cargo test --workspace` passes 1,448 tests; `cargo test --workspace --all-features` passes
  1,452 tests. The `Audio engine` category is 237 tests.

## 4. Known limits and honest statements

- **No real device or listening claim.** The tests are headless and offline. No hardware row,
  measured device latency, live audio capture or perceptual listening review is claimed for
  these changes. The tab-switch plan install is exercised by the engine install tests, not by
  an opened device in the automated suite.
- **Helm parity is behavioural, not byte-for-byte.** The oscillator waveform tables remain
  floating-point band-limited implementation, not Helm's fixed-point tables; the unison level
  normalisation stays `1/voices` where Helm uses `sqrt(1/voices)`; the oscillator feedback
  transpose/tune surface is delivered in the follow-up; the LFO periodic shapes are
  floating-point and the random generator is a deterministic xorshift. The page maps Helm's
  LFO sync styles and schedules retrigger/playhead reset events. These differences are recorded in
  [`AUDIO-HELM.md`](AUDIO-HELM.md) and [`AUDIO-SYNTH.md`](AUDIO-SYNTH.md).
- **Filter response and drive.** `filter_response_db` and `filter_response_db_with` report
  the small-signal linear magnitude and do not model nonlinear drive, keytrack, envelope
  depth or the blended 24 dB inter-stage tanh. The drawn curve is the linear response of the
  target settings.
- **Envelope-time targets.** The engine exposes target constants and modulation inputs for
  all three envelopes. The default acyclic template wires only the amplitude envelope's
  inputs; the filter and modulation envelopes are matrix sources, so wiring the same matrix
  back into their time inputs would be a cycle.
- **Open H2 work.** Mono note-priority details, the full step/pyramid alias table and per-voice
  waveform/LFO views remain open. The modulation-source readback, feedback transpose/tune,
  polyphony limit, velocity track, portamento type and LFO/step/arp/effect tempo sync are
  delivered; the mod-wheel, raw pitch-wheel and per-voice random matrix sources landed after
  the 0.5.2 review.
- **Hosting deferred, and no hardware MIDI capture.** The second follow-up delivers the step
  sequencer, arpeggiator, local patch bank, MIDI/MPE parser/router, pitch-bend range and an
  operating-system MIDI input adapter on the worker. Plugin hosting is deferred on request,
  and a real MIDI device capture is not part of this review.

## 5. Recommendation

The H1 wiring and the Oscillators, Sub, Mixer, Filter, Envelopes, LFOs, Modulation, Feedback,
Effects, Time/pattern, Presets and Input comparison rows are ready to stay marked done on
`dev` with the parity notes above. The two follow-ups delivered the modulation readback,
feedback transpose/tune, effects chain, step sequencer, arpeggiator, patch bank, MIDI/MPE
parser, pitch-bend path and OS MIDI input adapter. The remaining work is the step/pyramid alias
table, mono note-priority details, per-voice waveform/LFO views, a hardware MIDI capture and
host adapters.

## 6. Follow-up — Modulation, Feedback and Effects

**Scope.** The follow-up closes the **Modulation**, **Feedback** and **Effects** rows:
`OscStack` gains the Helm-shaped delayed feedback loop with transpose/tune; the default Synth
template grows to sixteen rows and gains aftertouch, note and gate sources; `ModulationReadback`
publishes the matrix sources per voice through fixed atomic slots; the five effect nodes and
`VoiceBuilder::with_effects` add a master-tail chain; and the Synth page wires the effects,
feedback controls, aftertouch, source chips, row highlights and source meters. `vn-ui::audio`
gains `ModMeterView` and highlighted matrix rows.

**Verification.** Unit tests cover each effect's bypass and behaviour, the feedback
transpose/tune change, the sixteen-row template with live readback (including aftertouch), the
`VoiceBuilder` effects keys and bypass defaults, and a full effects-plus-readback graph under
the allocation guard. The app tests cover the Synth tab's new effects card, feedback controls,
aftertouch label, sixteen-row matrix and source chips; the `vn-ui` tests cover the highlighted
matrix and meter view. The workspace gate is the final check.

**Limits.** This is not a listening review. The effects are Helm-shaped, not literal ports:
distortion follows the four shapes, while delay and stutter take their time from the page's
Seconds/Tempo/Dotted/Triplets selectors,
reverb uses a Freeverb-style comb/all-pass network with its own tunings, formant uses this
crate's own vowel table, stutter's two-rate loop is not Helm's resample loop, and the chain is a
master tail after the DC blocker rather than Helm's per-voice formant/stutter placement.
Matrix source/target routes remain fixed at build and source chips only highlight rows;
aftertouch reaches sounding voices from the page, the MIDI parser or the app's OS MIDI input
adapter, and a hardware MIDI capture is not part of this review. The readback is block-rate and
optional; it is not a per-sample trace or a stored patch field.

## 7. Follow-up — Time/pattern, Presets and Input

**Scope.** The second follow-up closes the **Time/pattern**, **Presets** and **Input** rows.
`StepSequencer` adds a tempo-synced 32-step generator with value/position readback and a new
matrix row; `Arpeggiator` schedules held notes through the existing allocator; the Synth page
gains editable step bars, tempo/steps/smoothing controls, an arpeggiator card and a local
`SynthPatch` bank; the keyboard gains a bend wheel and 0–48 semitone range; `VoiceSignal` gains
a normalized pitch-bend channel; and `MidiParser`/`MidiMessage` decode MIDI 1.0 channels,
notes, pressure, controllers and 14-bit bend. The page routes channel 1 broadly and channels
2–16 per member note through an in-process byte field.

**Verification.** `vn-audio` tests the step value/position rule, arpeggiator orders/octaves
and the MIDI parser (running status, velocity-zero note-off, pressure, controllers, 14-bit
pitch bend and SysEx/realtime skipping); the full graph, readback and allocation guard include
the sequencer; the app tests pattern/patch/arp/midi-hex/defaults, the patch bank round trip,
damage preservation and a newer-version refusal. The workspace gate is the final check.

**Limits.** This is not a hardware MIDI test and not a Helm patch-format compatibility claim.
The app opens an OS MIDI input through `midir` 0.11.2 on its worker and forwards raw bytes to
the frame; no hardware capture verifies a physical device. MPE timbre, zone configuration and
RPN bend range are not implemented. The arpeggiator clock is control-side and can be late on a
stalled UI; the step sequencer itself is sample-rate. The page's sync styles, free rates and
retrigger/playhead choices are delivered, while an A5 sample-accurate transport is still open.
The patch document is the application's control format, not an engine graph or host-state
serialization.

## 8. Follow-up — per-voice analysis, panel revision and Helm audit

**Scope.** The amplitude envelope joins the lock-free `ModulationReadback` as an analysis-only
slot (source count 12). The Synth page adds a bounded `VoiceEnvelopeHistory` and a Voice ·
Analysis card for the selected voice's amplitude, filter and modulation timelines. The panel
moves the keyboard into a narrower right-hand card beside a new Voice · Dynamics card, and the
knob widget adds eight logical pixels above its circle. The Helm study is re-audited against
the pinned source: the Analysis, Voice policy and Tempo sync rows close, the Host row is
deferred, and section 9 records the remaining gaps at that moment (extra modulation sources,
formant tuning, patch-browser features and per-voice waveform/LFO views). The modulation-source
gap was closed after this review.

**Verification.** `vn-audio` asserts the amplitude-envelope readback in the full-template
test; `vn-core-demo` tests the bounded envelope history and the reset on voice selection, and
the headless Audio page test checks the Voice · Analysis and Voice · Dynamics cards and the
full control set. The gate covers fmt, clippy, tests, docs, audits and notices.

**Limits.** The envelope trace is a control-side UI-frame sample of a block-rate readback, not
a per-sample waveform; per-voice waveform and LFO traces remain open. The layout change is
covered by headless drawing and a local window capture, not a pixel-regression suite. Plugin
hosting stays deferred, and the Helm audit's new gaps are recorded rather than silently
implemented.
