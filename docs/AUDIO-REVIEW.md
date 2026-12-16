# Audio review — H1 Synth wiring and the H2 voice-parity slices

**Status (2026-12-16).** Review of the work on `dev` after 0.5.1: the H1 Synth wiring commits
`bde946a`, `55f2e71` and `fa17693`, plus the oscillator/sub/mixer parity change that closes those
three rows in [`AUDIO-HELM.md`](AUDIO-HELM.md). The review checks the engine contract, the
behavioural Helm comparison and the repository gate. It is **not** a recorded hardware row and
it is not a listening or perceptual test.

## 1. Scope

The reviewed changes are:

- `VoiceBuilder` gained up to three shared LFOs, an optional master filter and an optional
  per-voice filter envelope; the default template now carries one cutoff matrix row per shared
  LFO and a filter-envelope row.
- `vn-ui::audio` gained the playable `KeyboardView` returning `KeyboardEvent` values.
- The demo's Synth tab owns a 16-voice prepared plan. The keyboard drives the real
  `VoiceAllocator`/`VoiceAtlas`; the Synth and Signal & mixer tabs install their matching
  prepared plan at a block boundary; Analysis keeps the running graph.
- `Envelope` gained delay, hold and curve; `OscStack` gained noise, sub octave, a second
  unison bank, per-oscillator transpose/tune/harmonize, bidirectional cross modulation and a
  primary level; `Filter` gained 24 dB answers, drive and keytrack.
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
- **Modulation semantics.** The default voice template's matrix rows were checked for stable
  indices: row 0 velocity→gain, rows 1–3 shared LFOs→cutoff, row 4 filter envelope→cutoff.
  A negative depth inverts a row; all rows are live targets broadcast to every voice.
- **Oscillator behaviour against Helm.** The reference behaviour was read from Helm's public
  source at the pinned commit as a behavioural comparison only. The paired detune slots and
  ±100-cent clamp, harmonize's harmonic-series ratios, the ±48-semitone transpose and ±100-cent
  tune ranges, bidirectional sine cross modulation and the four mixer level controls are
  implemented and tested. No Helm source, skin, font or asset was copied into the MIT audio
  crates.
- **Filter/envelope behaviour.** Delay, hold, curve, the optional filter envelope, 24 dB
  answers, drive and keytrack have rule tests. The response helper intentionally reports the
  pre-drive, zero-keytrack curve; that is stated in the documentation.
- **UI wiring.** Headless tests cover the three tabs, the Synth controls, the five-row matrix,
  the keyboard press/release event path, the allocator state, the synth plan render, the
  previews and narrow-width fit. The UI remains a consumer of parameters and events; it does
  not duplicate the DSP.

## 3. Verification

- `cargo xtask ci` passes (fmt, clippy with warnings denied, tests, docs and the four audits).
- `cargo test --workspace` passes 1,396 tests; `cargo test --workspace --all-features` passes
  1,400 tests. The `Audio engine` category is 198 tests.
- The allocation guard, layer audit, `unsafe=forbid` audit and pure-crate checks are part of the
  gate and pass.

## 4. Known limits and honest statements

- **No real device or listening claim.** The tests are headless and offline. No hardware row,
  measured device latency, live audio capture or perceptual listening review is claimed for
  these changes. The tab-switch plan install is exercised by the engine install tests, not by
  an opened device in the automated suite.
- **Helm parity is behavioural, not byte-for-byte.** The oscillator waveform tables remain
  floating-point band-limited implementation, not Helm's fixed-point tables; the unison level
  normalisation stays `1/voices` where Helm uses `sqrt(1/voices)`; and the oscillator feedback
  transpose/tune surface is still open. These differences are recorded in
  [`AUDIO-HELM.md`](AUDIO-HELM.md) and [`AUDIO-SYNTH.md`](AUDIO-SYNTH.md).
- **Open H2 work.** Filter shelves and slope blending, mono note-priority/velocity details,
  the full step/pyramid alias table and per-voice modulation/envelope readback remain open.
- **Filter response view.** `filter_response_db` does not model nonlinear drive or keytrack;
  the drawn curve is the linear response of the target settings.
- **No preset or host path.** Presets, effects, the step sequencer/arpeggiator and the
  MIDI/MPE/CLAP input path remain outside this review.

## 5. Recommendation

The H1 wiring and the Oscillators, Sub and Mixer comparison rows are ready to stay marked done
on `dev` with the parity notes above. The next slice should be chosen by user-visible value:
filter shelves/slope blending or per-voice readback for the modulation display, followed by the
remaining effects/preset and input work in the plan.
