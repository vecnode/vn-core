# Tests

A categorized inventory of the suite's tests, measured to show where coverage is strong and
where the next improvement should go. The counts are of test functions and doctests, not lines
of code.

## Measurement

Measured on 2026-12-17 with the workspace at `0.5.4` plus the Synth page, modulation routing
R1–R3 and R4a, the audio conformance, the original factory patch bank and the current audio
documentation:

```text
cargo test --workspace --all-features -- --list
```

The all-features workspace is **1,508 tests**:

| Type | Count |
| --- | --- |
| Unit tests (`#[test]` in libraries and the reference application) | 1,398 |
| Integration tests (`crates/*/tests/*.rs`) | 104 |
| Doctests | 6 |
| **Total** | **1,508** |

The default workspace run is 1,504 tests; the feature-gated tests account for the difference.
The gate runs the default workspace suite and the all-features suites for `vn-ui`,
`vn-core-demo`, `vn-audio-file` and `vn-audio-session`.

## Categories

The categories are assigned by test binary so a test is counted once.

| Category | Tests | What it protects |
| --- | ---: | --- |
| Audio engine | 312 | Planning, graph install/fade, events, targets, parameter metadata, offline rendering, DSP quality, voice allocation (including the live polyphony limit and portamento type), the velocity-track curve and tempo-sync arithmetic, thirteen-code LFO generation and reset, two full oscillators (unison, transpose/tune, harmonize, bidirectional cross mod, noise, sub octave, feedback amount/transpose/tune, mixer levels and measured harmonics), three envelopes with delay/hold/curve and time inputs, envelope-time targets, filter blend/shelf/drive/keytrack/envelope-depth modes, the 32-row modulation matrix (including mod-wheel, raw pitch-wheel and random channels), route catalogue/validation, R1/R2/R3 target inputs, the R4a amplitude-envelope source with control-level readback, the route-aware voice template, feedback loop, modulation-source readback, the five effects, the step sequencer (with its reset trigger and widened timing ranges) and arpeggiator, MIDI parsing, pitch bend, voice builder, pure waveform/filter-response previews and allocation-free render paths. |
| Audio device | 49 | Device/format selection, cpal callback paths, bounded input/output rings, the output tap, overload counters, capture, classification and recovery advice. |
| Audio file, rate and session | 34 | WAV RIFF/codec tests, FLAC feature tests, file/live rings, rate profiles, adaptive feeding and latency aggregation. |
| Audio analysis | 14 | Spectrum calculation: sine/two-tone/DC calibration, silence floor, streaming parity, window sizes, power smoothing, reset, no-allocation push, configuration and non-finite input. |
| Core primitives | 252 | Pure values, parsing, formatting, notices, jobs, targets, hashing and the small binary/signature parsers. |
| Documents and parsers | 200 | Markdown/PDF/document encoding and parsing, Docker argv/JSON, fuzz tests and the bounded PDF text reader. |
| Graph | 77 | Value graph compilation, cycles, budgets, evaluation, memoization and the versioned graph document. |
| Network and media | 125 | Bounded HTTP, downloads, cache, Ollama data, HTML/HLS/media parsing and network failure paths. |
| Platform and system | 110 | Files, locks, processes, paths, jobs, hashing, autostart, watches, git, machine inventory. |
| Shell and reference app | 245 | Shell chrome, screens, preferences, the demo's jobs and the Audio page's headless render/tab/control/transition/narrow-width tests, including the Synth surface, its allocator and graph switch, the route editor and R1–R4a target catalogue, version-2→3 patch migration, the polyphony/velocity-track/portamento controls, tempo-sync target mapping, mod-wheel CC1, pattern controls, the embedded original factory bank and local patch bank, MIDI byte router, selected-voice envelope history, MIDI Learn, multi-input/hot-plug state, and Helm `.helm`/`.helmbank` exchange with user folders and patch metadata. |
| UI kit and headless | 206 | Palette/contrast, widgets, charts (including the spectrum chart and peak label), the pure audio-instrument views including the playable keyboard and draggable envelope editor, document painting, node canvas and the headless egui harness. |
| **Total** | **1,615** | |

Audio subcategory detail:

| Subcategory | Tests | Where |
| --- | ---: | --- |
| Engine unit and integration | 312 | `vn-audio` (including the voice allocator with its live polyphony limit, polyphonic steal-legato and portamento type, the velocity-track curve and tempo-sync arithmetic, LFO waveforms/reset, two oscillators with Helm unison gain, transpose/tune/harmonize/cross mod, noise, sub octave, feedback amount/transpose/tune and mixer levels, measured harmonics, Helm-law envelopes and time inputs, amplitude envelope-time targets and the R4a amplitude-envelope source with control-level readback, Helm 24 dB filter blend/shelf/drive/keytrack/envelope-depth modes, the modulation matrix and its mod-wheel/raw-pitch-wheel/random channels, route catalogue/validation, R1/R2/R3 target inputs and their node tests, the route-aware voice template, readback, Helm effects, step sequencer with reset, the audio-rate `ArpeggiatorNode` and generated events, MIDI parser, pitch bend, voice builder, preview helpers and their allocation guard, the Helm oscillator/modulation/effect fixture guards, and the signal-quality guards) |
| Device layer | 49 | `vn-audio-io` (including the output tap and stereo order) |
| File codec and live rings | 25 | `vn-audio-file` (including the `no_alloc_live` integration and doctest) |
| Rate adapter | 5 | `vn-audio-rate` |
| Session composition | 4 | `vn-audio-session` |
| Spectrum analysis | 14 | `vn-audio-analysis` |

## What is already strong

- **The audio engine has the deepest defense in depth.** Partition invariance, direct/split/
  offline equivalence, event ordering, target semantics, tail/latency compensation, DSP
  quality measurements and `assert_no_alloc` guards all exist.
- **The audio device layer tests its callback boundaries without pretending they are hardware.**
  Overloads, formats, rings, the output tap, classification and recovery advice are covered;
  the missing part is recorded hardware evidence, not a unit test.
- **The synth core has tested policy, modulation and oscillator machinery.** The voice allocator
  is tested for free-voice selection, retrigger, released-before-held stealing, sustain, mono and
  legato, all-off, reset, clamps, note-to-frequency mapping, portamento, the live polyphony limit
  and portamento-type gating; the velocity-track curve and the twelve-division tempo arithmetic
  are tested directly; `VoiceSignal` covers the mod-wheel and raw pitch-wheel channels and the
  per-voice random retrigger; the LFO is tested for
  all thirteen waveform codes, rate, depth, phase, waveform changes, deterministic random state,
  reset and invalid events; `OscStack` is tested for all twelve waveforms, the sub-shuffle warp,
  the seeded noise source, the two sub-octave choices, both unison banks, per-oscillator
  transpose/tune/level, harmonize, bidirectional cross modulation, unison level normalisation,
  detune/spread stereo separation, feedback amount/transpose/tune, saturation, sync, portamento,
  reset and bounded output; the harmonic-profile test measures the sine, saw, square and
  triangle at 44.1, 48 and 96 kHz. The five effects are tested for bypass, tails, impulse
  timing, vowel morphs and repeat slices; the readback is tested for signed per-voice values
  and malformed slots. The envelope is tested for delay, hold, curve shaping and audio-rate time inputs,
  and the filter for the 12/24 dB, blend and shelf responses, drive, invertible keytrack and
  envelope depth; the filter envelope is tested as a gated matrix source and the modulation
  envelope and per-voice LFO are tested as gated sources. Amplitude envelope-time targets are
  tested by stretching the attack. The modulation matrix and voice builder are tested for
  bounded rows, live signed depth parameters, inversion, clamping, audio-rate source/target
  behaviour, stable keys, a 16-voice render, default filter and velocity amplitude, shared and
  per-voice LFOs reaching the cutoff, retrigger and sustain event order, the legacy
  nineteen-row template and the route-aware template with live readback (including the new
  expression sources), the effects chain, and a complete per-voice modulated graph. Route tests
  cover the source/target catalogue, validation rules, a route-free and a 32-route plan, a
  filter envelope-time target without its source, a refused envelope cycle, a refused
  amplitude-envelope cycle, a refused poly-LFO-own-target cycle, every R2
  oscillator/filter/per-voice-LFO target at a non-zero modulation value, the R3 shared targets
  and effect inputs, the R4a amplitude-envelope source into oscillator and filter targets, the
  control-level readback and the input-order and builder input-count checks, and
  sample-for-sample parity between the routed and fixed templates for the legacy route set and
  its nonzero subset. The allocation guard also runs all of those paths, including the fixed
  full effects-plus-readback graph, a route-aware graph with envelope and R2 targets and a
  routed graph with the amplitude-envelope source.
- **The spectrum path has its own tests at both edges.** The analyzer's calibration, streaming
  parity, window sizes, smoothing, silence, stereo order and no-allocation push are tested;
  the tap's whole-frame drops and the callback copy are tested under the allocation guard; the
  chart has headless draw/bounds tests; the demo tests L/R selection and the window/smoothing
  controls.
- **Core primitives and document/parsers carry the largest test counts.** The foundation and
  the parsers are well protected by unit tests.
- **UI is tested headlessly.** The suite asserts what the egui kit draws, the pure audio
  instrument views (knob, wave, filter response, envelope, LFO, scope, step, highlighted
  matrix, modulation meters, voice meter) and the Audio page's Synth/engine/analysis controls
  without a window or a device.

## What is missing or should be improved

1. **Real device evidence remains the biggest gap.** Hardware rows, the real input-callback
   allocation guard, measured loopback rows and the 24-hour soak are not unit tests and cannot
   be invented by them.
2. **The session's device path is compiled but not opened by an automated test.** The feeder
   and latency logic are tested offline; a real-device session test would be the next
   integration layer.
3. **Codec tests are deterministic, not fuzzed.** WAV and FLAC have malformed/truncated tests,
   but a generated corruption/fuzz corpus would improve confidence in header scanning and
   codec error mapping.
4. **Only FLAC is delivered as a compressed codec.** Other formats remain deferred; a new
   codec needs its own licence/streaming review and tests.
5. **The sample corpus is not committed.** Fixtures are synthetic; a small CC0/public-domain
   corpus with provenance would strengthen content tests.
6. **The spectrum has L/R, window and smoothing controls, not a full analyser.** Mid/Side,
   dual traces, overlap/zero-padding, a window-shape choice and a calibrated measurement claim
   are not implemented. Those are extension work, not hidden behavior.
7. **The UI test suite is headless and behavioral, not visual.** The Audio page opens on
   Synth and reaches the Signal and Analysis views from Info. The Synth tab has
   headless render tests at reference/narrow/small widths and at 100/125/150% scale, plus
   real-window captures in `docs/screenshots/audio-synth-reference.png` and
   `docs/screenshots/audio-synth-narrow.png`; pixel/visual-regression comparison with the
   design reference in [`mockups/audio-signal-deck.html`](mockups/audio-signal-deck.html) stays manual.
8. **Property tests are light outside audio.** The graph, parsers and codecs would benefit
   from small randomized/property suites; the existing fuzz tests are concentrated in the PDF
   reader.
9. **Hardware, network and timing tests have environment limits.** They must remain explicit
   about what was not run; a green suite is not a hardware row.
10. **The synthesizer core is covered through its current node set.** Two shared LFOs and one
   per-voice LFO, thirteen waveform codes and reset, three envelopes with delay/hold/curve and
   audio-rate time inputs, amplitude envelope-time targets, the filter envelope and modulation
   envelope, the noise source, the sub octave, two full oscillators with
   unison/transpose/tune/harmonize, bidirectional cross modulation, four mixer levels, a
   harmonic/alias profile at 44.1/48/96 kHz, 12/24 dB, blend and shelf filter responses, drive,
   invertible keytrack and envelope depth, feedback transpose/tune, modulation-source readback,
   the five effects, the 32-step `StepSequencer` value/position path, the `Arpeggiator` order
   and octave policy, the `MidiParser` running status/pitch-bend/channel tests, and the
   pitch-bend voice signal are tested. The reference application covers the pattern UI, the
   version-3 patch document and route migration, the embedded original factory bank, the local
   JSON bank, the route editor and the MIDI byte injection path; it also covers MIDI Learn
   bindings and target families, multi-input MIDI UI, missing-device selection retention,
   Helm `.helm` conversion and file I/O, `.helmbank` ZIP import/export with user folders, patch
   metadata round-trips and the Helm file modal. The OS MIDI input adapter is wired on the
   worker but has no hardware capture in the automated suite. The per-voice
   envelope history is bounded and oldest-first, and its amplitude readback slot is checked in
   the full-template test. R1/R2/R3 route editing is covered, including the shared targets,
   the shared matrix and the effect target inputs; R4a covers the amplitude-envelope source and
   its control-level readback. The E1–E7 Helm fixtures are `crates/vn-audio/tests/helm.rs`; the
   sine residual, waveform non-harmonic floor and steady-DC guards are
   `crates/vn-audio/tests/quality.rs`; the arpeggiator node, generated events, aftertouch
   fallback and polyphonic legato have their own
   tests, and the full synth no-allocation test drives the arpeggiator node in a block. The
   Helm evidence is recorded in [`AUDIO-HELM.md`](AUDIO-HELM.md); real Helm patch/bank fixtures
   are still V5 because Helm assets need licensing/provenance approval, and the Helm exchange's
   conversion limits are in [`AUDIO-HELM-GAPS.md`](AUDIO-HELM-GAPS.md). The full step/pyramid
   alias table, a hardware MIDI capture and a running-window Synth capture remain open; see
   [`AUDIO-ROUTING.md`](AUDIO-ROUTING.md), [`AUDIO-UI.md`](AUDIO-UI.md) and
   [`AUDIO-SYNTH.md`](AUDIO-SYNTH.md). Plugin hosting is deferred.

## How to keep the counts current

1. Run `cargo test --workspace --all-features -- --list`.
2. Count lines ending in `: test`.
3. Attribute each binary to one of the categories above. For an integration binary, use the
   crate whose `tests/` folder it belongs to.
4. Update the badge and category table when the count changes deliberately.

The category table is a coverage map, not a quality score. A large count in a category is not
proof that its behavior is correct; the `Audio engine` row is strong because its tests measure
behavior and allocation, not because it has many tests.
