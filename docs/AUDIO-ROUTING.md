# Live modulation routing — plan

**Status: R1–R4 and F1/M1 implemented; U1 in progress (U1.6 complete).** This is the contract for the
synthesizer work: a source can be routed to any supported destination. R1 delivered the route
contract, the route-aware voice matrix, version-3 patches and the route editor; R2 delivered
the oscillator, filter and per-voice LFO targets; R3 delivered the shared matrix, the shared
performance source and the shared LFO, effect and master targets; R4a delivered the
amplitude-envelope source and its control-level readback; R4b recorded the Helm reference
fixtures and measured deltas. F1 delivered formant per-band tuning and the X/Y pad, per-voice
waveform tracing and the destination-overlay view; M1 delivered typed RPN data entry, MPE
zone/timbre handling and the hardware-capture row. The later slices remain listed in section 7.

Agreed boundaries:

- **No Helm patch compatibility.** Patches are vn-core's own `SynthPatch` documents; the
  factory bank is the 24 original patches in [`presets/factory.json`](../presets/factory.json).
  `.helm` import is not a goal.
- **No plugin hosting.** VST/AU/LV2/CLAP hosts stay out of scope. The clickable keyboard and
  MIDI input remain first-class.
- **Helm is a measurement reference only.** The pinned Helm engine may be built out-of-tree
  for audio comparison; no Helm source, assets or presets enter the repository.
- **Order.** Routing and targets first, then formant per-band controls and per-voice
  waveform/LFO traces, then the full Synth-page pass toward the mockup.

## 1. What R1 delivered

The route catalogue lives in `crates/vn-audio/src/routing.rs`: 14 source descriptors at R1
(R4a adds the fifteenth, below) and the 23 voice target descriptors that existed before R1 (R2
adds 24 more, below), with stable keys, source and target kinds, units and full-scale values.
Validation covers unknown keys, unavailable sources and targets, duplicate pairs, the 32-row
voice capacity, non-finite depth, source/target kind and the envelope cycle. `MAX_SHARED_MODULATION_ROWS = 16` is the
shared-matrix bound carried into R3.

`VoiceBuilder::build_routed` builds a route-aware voice template; the existing fixed
`build()` template is unchanged. The routed template wires only the sources its route list
uses, keeps the stable `MATRIX_TARGET_*` channels, and agrees with the fixed template sample
for sample for the legacy route set, including after zero-depth rows are dropped. Target
wiring follows the routes: envelope-time targets add the envelope's modulation inputs, and an
envelope cannot be both a source and an own time target. The shared matrix, the shared
performance source and the shared targets arrive in R3, below.

`SynthPatch` is now version 3 and stores `routes: [{source, target, depth}]`. A version-2
document is migrated through this legacy 19-row table when a bank is read or a patch is
applied; rows at depth zero are dropped. The 24 factory patches are version 3 with equivalent
route lists. The matrix card is a route editor: source and target dropdowns, signed depth,
add/remove, at most 32 routes. Depth stays on the live parameter rail; a changed shape
prepares and installs a new plan at a block boundary. The table below is now the legacy
migration table, not the current patch format:

| Row | Source → target |
| ---: | --- |
| 1 | velocity → amplitude gain |
| 2–4 | shared LFO 1, shared LFO 2, per-voice LFO → cutoff |
| 5–6 | filter envelope, modulation envelope → cutoff |
| 7–8 | velocity → amplitude attack; modulation envelope → amplitude decay |
| 9–12 | aftertouch → cutoff; aftertouch → amplitude gain; note → cutoff; gate → amplitude gain |
| 13–15 | velocity → amplitude decay; aftertouch → amplitude attack; modulation envelope → amplitude release |
| 16–18 | raw pitch wheel, mod wheel, per-voice random → cutoff |
| 19 | step sequencer → cutoff |

At the end of R1 the target set was amplitude gain, cutoff and envelope-time inputs. R2 adds
the oscillator, filter and per-voice LFO targets; shared targets arrive in R3, and the
amplitude envelope becomes a source in R4a.

### R2 delivered

The voice target catalogue now has 47 targets: the R1 set plus 17 oscillator targets (pitch,
levels, shape, feedback and unison detune), five filter targets (resonance, blend, drive,
keytrack amount and envelope depth) and two per-voice LFO targets (rate and depth). The source
catalogue is still 14 sources; the amplitude envelope arrives in R4a.

Each node has flag-selected modulation inputs with a stable order, and the routed template
enables only the inputs its route list names:

- `OscStack` takes modulation for transpose, tune, oscillator 1/2 level, sub/noise level,
  cross modulation, feedback amount/transpose/tune, saturation, pulse width, sub shuffle and
  unison detune. The base parameters remain the declared controls and the input adds before the
  documented safety clamp.
- `Filter` wiring keeps cutoff, Q, the keytrack-note input and the envelope input compatible,
  and appends blend, drive, keytrack-amount and envelope-depth inputs. Keytrack amount is a
  separate input from the played-note keytrack input.
- `Lfo` takes optional rate and depth inputs. The routed template creates a targeted per-voice
  LFO after the matrix and rejects `poly_lfo → poly_lfo_frequency/amplitude` while `poly_lfo`
  is also a route source.
- Both node-test suites check every R2 target at a non-zero modulation value, the input order,
  the target round trip and the builder's input count. The route editor now offers all R2 keys
  and shows each target's unit/full-scale label; it still stores a normalized signed depth.

R2 does not add shared targets, the shared performance source, effect/master targets or the
shared matrix; those arrive in R3.

### R3 delivered

The target catalogue now has **65 targets**: the 47 R1/R2 voice targets, four shared LFO
targets, the master gain target and thirteen effect targets. At the end of R3 the source
catalogue had 14 sources; R4a adds the amplitude envelope below.

- **Shared matrix.** When at least one shared target is routed, the builder adds one
  `ModulationMatrix` for the shared targets, bounded by `MAX_SHARED_MODULATION_ROWS = 16`.
  It receives only the mono sources its route list uses, and its output channels are the
  stable shared target order (the four shared LFO controls, master gain and the thirteen effect
  controls). The voice matrix remains the 32-row matrix for per-voice targets. Validation
  counts each matrix against its own capacity.
- **Shared performance source.** A `SharedPerformance` node carries the mono mod-wheel and raw
  pitch-wheel values for the shared matrix. The per-voice `VoiceSignal` channels remain for
  per-voice targets, so a patch keeps one value per route kind.
- **Shared LFO and master targets.** When a shared LFO rate or depth is routed, that LFO is
  created after the shared matrix with only the enabled modulation inputs and is wired from
  the matrix. A shared LFO that is both a shared-matrix source and a shared target is refused
  as a cycle. `master_gain` adds an optional modulation input to the mixer, after the voice
  sum and before the DC blocker.
- **Effect targets.** `Distortion`, `Delay`, `Reverb`, `Formant` and `Stutter` each gain
  optional modulation inputs behind a builder flag, appended after the audio channels in a
  per-node stable order and enabled only when a route names them. The routed template wires
  the shared matrix outputs to those inputs; a graph without the effect chain refuses the
  targets. The depth ranges, with safety clamps, are:
  - Distortion drive ±30 dB, mix ±1;
  - Delay time ±2000 ms (clamped to 1 ms and the buffer's maximum), feedback ±95 percentage
    points (clamped to ±95) and mix ±1;
  - Reverb damping ±1, feedback ±0.19 (clamped to 0.8–0.99) and mix ±1;
  - Formant X and Y ±1 (clamped to 0–1);
  - Stutter rate ±31 Hz (clamped to 1–32 Hz), resample rate ±7.75 Hz (clamped to the minimum
    resample rate and 8 Hz) and softness ±100 percentage points (clamped to 0–100).
- **Editor and tests.** The route editor offers shared targets only from the five mono
  sources and shows each target's full-scale value in its unit. Engine tests cover the
  per-node input order, a non-zero audible response for every effect target, the routed
  builder's input counts, route validation (effect availability, shared capacity, shared-LFO
  cycles), the editor's mono-source filter and a routed allocation guard that includes the
  effect targets.

### R4a delivered

The source catalogue now has **16 sources**. The amplitude envelope is the fifteenth, key
`amp_envelope`, kind `poly`; it is available in every voice template and therefore cannot feed
a shared target. The M1 timbre source (CC 74) is the sixteenth, key `timbre`, kind `poly`, and
reaches the matrix through its own `VoiceSignal` channel rather than through aftertouch.

- **Control level, not audio output.** In the routed template the amplitude envelope is a
  control-level `Envelope::new(1)` generator fed a DC signal: its output is the shaped
  `0..=1` envelope level. It is created before the voice matrix when the route list uses it as
  a source, and after the matrix when it is only an envelope-time target (the two cases cannot
  be combined). The audio is multiplied by that level through a linear `Gain` after the
  oscillator and before the filter. The fixed `build()` template keeps its audio-multiplying
  `Envelope`; the routed legacy route set still matches it sample for sample, bit for bit.
- **Readback.** `Envelope` now publishes the shaped envelope level rather than the audio
  sample multiplied by the level. For the filter and modulation envelopes, whose input is
  DC, the value is unchanged; for the amplitude envelope the per-voice analysis trace and the
  matrix source now agree and stay in `0..=1`.
- **Cycle rule.** Amplitude-envelope time targets now own `ModulationSource::AmplitudeEnvelope`.
  Any route list that uses the amplitude envelope as a source and also targets an amplitude
  envelope time parameter is refused with `EnvelopeCycle`, including the direct
  `amp_envelope → amp_attack/...` case. The rule is the same one the filter and modulation
  envelopes already follow.
- **No patch change.** `SynthPatch` stays version 3. The new source key is additive, the
  factory bank and the default new patch are unchanged, and existing patches keep their sound.
- **Editor and tests.** The Synth page's existing “Amp env” chip is now a live route source;
  the help text no longer calls it analysis-only, and the shared-target filter already excludes
  it because it is polyphonic. Tests cover source availability and kind, the refused
  amplitude-envelope cycle, routed wiring into oscillator and filter targets, an audible
  response at a non-zero depth, the control-level readback, sample-for-sample parity with the
  fixed legacy template and an allocation-free routed render with the new source.

## 2. Route model

A route is one source, one target and one signed depth. Source and target are stable string
keys in a vn-core patch and resolve to engine descriptors at plan build.

- **Source kinds:** `mono` (one value for the whole instrument) and `poly` (one value per
  voice). A mono source may feed either matrix; a poly source may feed only the voice matrix.
- **Target kinds:** `voice` (per-voice parameter) and `shared` (global parameter). A `voice`
  target accepts both source kinds; a `shared` target accepts only `mono` sources.
- **Depth:** a signed value in `-1..=1`, kept normalized as the matrix already defines it.
  Every target descriptor declares what depth `1.0` means in its own unit, so the page can
  show meaningful ranges (for example "±48 semitones" for oscillator transpose). The engine
  contract stays normalized; the editor converts the label only.
- **Uniqueness:** at most one route per `(source, target)` pair. A duplicate is a validation
  error, not a silent merge.
- **Cycle rule:** the builder refuses a route list that closes a graph cycle and reports the
  offending source/target pair. The UI filters combinations it can reject up front and shows
  the builder's message for the rest.
- **Capacity:** the voice matrix grows from 19 to **32 rows** (legacy default rows remain
  available); the shared matrix holds up to **16 rows**. These are real-time bounds, not UI
  limits; a route list over the bound is refused. The matrix only loops over rows that exist,
  so raising the storage maximum does not add render cost to a patch that uses fewer.

## 3. Engine design

### 3.1 Two matrices, route-aware wiring

Each prepared voice graph gets:

- a **voice matrix** for `voice` targets, with the sources the route list uses wired in; and
- one **shared matrix** (when at least one `shared` target is routed) for `shared` targets,
  with the mono sources its routes use wired in.

R3 uses both shapes in the routed template; the legacy fixed `build()` template is unchanged.
The route list is an input to `VoiceBuilder::build_routed`. For each
route the builder adds a matrix row with the fixed source and target and connects the matrix
output to that target's modulation input. Resolving patch keys reports an unknown source or
target; validation reports a source/target kind mismatch, a duplicate pair, an over-capacity
list, a non-finite depth and a cycle. The reference application supplies the routes from the
patch; the engine does not embed the 19-row default table. A small helper in the application
keeps the legacy route table for old patches and for a new patch.

The recommended first implementation keeps **source/target fixed for a prepared plan**:

- **Depth changes are live** and never rebuild anything; they remain ordinary matrix
  parameters and are sample-accurate.
- **Route-set changes** build a new prepared plan off the audio thread and install it at a
  block boundary through the existing plan-install path. The plan may cut/fade and releases
  sounding notes because the voice template changes; the page says so when a route edit is
  applied. The alternative—a runtime crossbar that changes routes without a plan install—needs
  a way to break cycles for nodes that are both sources and targets (LFOs, envelopes) and a
  per-sample routing cost. It is a possible later optimisation, not the first slice.

This decision is why a route-aware build is recommended now: it makes all valid routes
possible, keeps the real-time path a fixed DAG and avoids hiding feedback behind a delay
before the graph engine has a reviewed cycle-breaking contract.

### 3.2 Source inventory

| Key | Kind | What it carries |
| --- | --- | --- |
| `velocity` | poly | note velocity, `0..=1` |
| `note` | poly | key, normalized `0..=1` |
| `aftertouch` | poly | channel/poly aftertouch value as the voice sees it |
| `gate` | poly | gate, `0` or `1` |
| `pitch_bend` | poly | performance pitch bend, `-1..=1` |
| `random` | poly | deterministic per-voice random, `-1..=1` |
| `filter_envelope` | poly | filter-envelope level |
| `mod_envelope` | poly | modulation-envelope level |
| `amp_envelope` | poly | amplitude-envelope control level, `0..=1` |
| `poly_lfo` | poly | per-voice LFO output |
| `mono_lfo_1`, `mono_lfo_2` | mono | shared LFO outputs |
| `step_sequencer` | mono | smoothed step value |
| `mod_wheel` | mono | CC 1 value, `0..=1` |
| `pitch_wheel` | mono | raw pitch wheel, `-1..=1` |
| `timbre` | poly | MPE timbre (CC 74), `0..=1` |

The catalogue implements every source in this table. Mono `mod_wheel` and `pitch_wheel` arrive
as per-voice `VoiceSignal` channels for voice targets and through the R3 `SharedPerformance`
node for the shared matrix. `amp_envelope` is the R4a source: the routed template exposes its
control level through a generator before the matrix and applies the audio level through a
linear gain after the oscillator. `timbre` is the M1 source and has its own `VoiceSignal`
channel, so it is independent of aftertouch. The legacy route set does not use either new
source, so its sound is unchanged.

### 3.3 Target inventory

The first implementation keeps every target the engine has today and adds the continuous
parameters that Helm's modulation vocabulary exposes. A target is identified by its patch key;
the descriptor also carries the kind, the node input, the unit and the full-scale range.

| Target group | Keys | Kind | Phase |
| --- | --- | --- | --- |
| Existing targets | `amp_gain`, `cutoff`, `amp_attack/decay/sustain/release/delay/hold/curve`, `filter_attack/decay/sustain/release/delay/hold/curve`, `mod_attack/decay/sustain/release/delay/hold/curve` | voice | R1 (done) |
| Oscillator pitch | `osc_1_transpose`, `osc_1_tune`, `osc_2_transpose`, `osc_2_tune`, `osc_feedback_transpose`, `osc_feedback_tune` | voice | R2 (done) |
| Oscillator level | `osc_1_level`, `osc_2_level`, `sub_level`, `noise_level` | voice | R2 (done) |
| Oscillator shape and feedback | `cross_modulation`, `osc_feedback_amount`, `saturation`, `pulse_width`, `sub_shuffle`, `osc_1_unison_detune`, `osc_2_unison_detune` | voice | R2 (done) |
| Filter | `resonance`, `filter_blend`, `filter_drive`, `keytrack`, `filter_env_depth` | voice | R2 (done) |
| Per-voice LFO | `poly_lfo_frequency`, `poly_lfo_amplitude` | voice | R2 (done) |
| Shared LFO | `mono_lfo_1_frequency`, `mono_lfo_2_frequency`, `mono_lfo_1_amplitude`, `mono_lfo_2_amplitude` | shared | R3 (done) |
| Effects | `distortion_drive`, `distortion_mix`, `delay_time`, `delay_feedback`, `delay_mix`, `reverb_damping`, `reverb_feedback`, `reverb_mix`, `formant_x`, `formant_y`, `stutter_rate`, `stutter_resample_rate`, `stutter_softness` | shared | R3 (done) |
| Master | `master_gain` | shared | R3 (done) |

The keys are the current parameter names where one exists. `osc_1_level` is the primary
oscillator level (`OSC_LEVEL`), not a new parameter; the target just exposes it to the matrix.
`delay_time` is the delay's time parameter; the app converts its synced unit when displaying
or wiring it.

Discrete or control-rate selections are **not** in the first route target set: waveform
selection, unison voice count, sub octave, hard-sync switch, filter type/form, LFO waveform,
sync/tempo/retrigger modes, step/arp patterns, portamento type, effect switches and voice
mode. They are control-rate or enumerated values rather than continuous audio-rate
destinations. If they are wanted later they take a separate control-rate route contract; they
must not be approximated by an audio-rate input that quantizes unpredictably.

Target scaling, in full-scale terms, is declared per descriptor. Examples: oscillator
transpose `±48` semitones, oscillator tune `±100` cents, level targets `±100` percentage
points, cross-modulation `±100` percentage points, cutoff keeps the existing five-octave
input, filter resonance uses the existing Q input range, and a shared LFO frequency target
uses an octave span. Each scale gets a test that proves the audible response at known depth.

### 3.4 Node work

The matrix itself does not need a runtime crossbar for this design: it remains a bounded
fixed-row audio-rate node. The work is on the nodes and the builder:

- `OscStack` (R2, done): optional modulation inputs for each listed pitch, level, cross-mod,
  feedback, shape and unison-detune target. Existing base parameters stay the declared controls;
  the modulation inputs add to them before the documented safety clamp.
- `Filter` (R2, done): the existing Q modulation input is now exposed to routes and the inputs
  needed by blend, drive, keytrack amount and envelope depth are appended. Cutoff, the
  keytrack-note input and the existing envelope input stay compatible.
- `Envelope`: existing time inputs cover the envelope targets; cycle validation decides which
  combinations are valid for a plan. Its readback publishes the shaped control level. The
  routed amplitude envelope is split into a control-level generator before the matrix and a
  linear `Gain` after the oscillator (R4a, done), so the envelope can feed the matrix without
  closing a cycle against the oscillator.
- `Lfo` (R2, done for the per-voice LFO; R3, done for the shared LFO targets): rate and depth
  modulation inputs.
- `Distortion`, `Delay`, `Reverb`, `Formant`, `Stutter` (R3, done): optional modulation inputs
  for the listed targets.
- `Mixer` (R3, done): master gain modulation input.
- `VoiceBuilder`: R1/R2 have the route-aware voice matrix, used-source input wiring, target
  wiring and typed route validation; R3 adds the shared matrix, the shared performance source
  and the shared target wiring. The existing `build()` methods remain and the default route
  table lives in application code.

Every modulation input is mixed into the parameter's target without allocating or locking.
Each new input is behind a builder flag so a graph that does not use it has the same channel
layout and render path as today.

### 3.5 Cycles and validation

The graph builder refuses a source that is not earlier than its target. With new targets,
valid routes must still produce a DAG. Examples of routes that would close a cycle:

- `mono_lfo_1 → mono_lfo_1_frequency` (an LFO driving its own rate);
- `filter_envelope → filter_attack/decay/sustain/release` (an envelope driving its own time);
- `poly_lfo → poly_lfo_frequency`;
- `amp_envelope → amp_attack/...` (R4a refuses the amplitude envelope as both a source and one
  of its own time targets).

A route-aware build can see the complete list and reject these explicitly. The plan does not
add an implicit delay to make them legal; the UI tells the user why a combination is
unavailable. This matches the existing rule that the filter and modulation envelopes are
sources and therefore are not wired into their own time inputs by the default template.

## 4. Patch document

`SynthPatch` version **3** carries a route list in place of the fixed 19-depth array:

```json
{
  "version": 3,
  "name": "Glass Horizon",
  "routes": [
    { "source": "velocity", "target": "amp_gain", "depth": 0.6 },
    { "source": "mono_lfo_1", "target": "cutoff", "depth": 0.22 },
    { "source": "step_sequencer", "target": "cutoff", "depth": 0.35 }
  ]
}
```

Loading rules:

- A version-2 document has no `routes` and keeps its `matrix_depths`. The loader expands the
  nineteen legacy positions through the fixed table in section 1 into routes; zero depths are
  dropped. The sound is unchanged.
- A version-3 document uses `routes` directly. Missing fields elsewhere still fall back to
  their control defaults.
- Saving writes version 3 with `routes`; the legacy depth array is no longer written. The
  loader keeps reading it for old documents.
- The 24 factory patches are regenerated as version 3 with the equivalent route lists. The
  bank's sound and names stay the same; the patch browser remains the user bank plus the
  embedded read-only factory bank.

Route validation happens before any plan is built. An unknown key, wrong source/target kind,
duplicate pair, over-capacity list or cycle is a sentence returned to the page, not a silent
skip.

## 5. Synth page

The matrix card is now a route editor and, while a source is selected, that source's
page-based modulation manager:

- Each route is one source dropdown, one target dropdown, a signed `ModulationSlider` depth
  strip and a remove control. The depth row shows the target's full-scale value and unit.
- Selecting a source lists only that source's destinations with their depth strips, remove and
  Overlay, plus an **Add destination** menu offering valid free targets; the destination
  controls on the page paint the route depth as a translucent highlight. With no source selected
  the full route editor remains.
- "Add route" adds a valid, non-duplicate pair with depth zero. A voice target accepts either
  source kind; a shared target is offered only for the five mono sources. Effect targets
  require a builder with the effect chain.
- Source chips and live modulation meters stay; selecting a source highlights every route
  using it. The amplitude-envelope chip is now a live route source at its control level.
- A structural edit (source, target, add or remove) prepares and installs a new plan at the
  next block boundary; a running Synth graph is cut, so sounding voices stop, and the patch
  notice reports that they were released. An invalid edit shows the builder's message and
  leaves the previous routes in place. A depth edit updates the live parameter immediately.
- Patch Save captures the routes; Load applies the route list and rebuilds only when the
  route shape differs. The factory bank uses the same path. More than 32 voice routes or 16
  shared routes, a duplicate, an unavailable source/target, an envelope cycle, a poly-LFO
  source-to-own-target cycle or a shared LFO that is both a shared-matrix source and a shared
  target is refused.

The detailed visual pass toward the mockup comes after the engine and target work. The route
editor is the first place where the mockup's matrix table and source chips meet the real
controls; the destination overlays and the four-column composition are not a prerequisite for
the route contract.

## 6. Verification

### 6.1 Engine tests

- Route validation: every source kind against every target kind, unknown keys, duplicate
  pairs, capacity, cycles and the exact error sentence.
- Builder: a route reaches the intended node input; an unused target is not wired; the
  prepared graph keeps its stable key layout; a route-free, a 32-route voice plan, a full
  shared plan, a plan covering every effect target and a plan using the amplitude envelope
  as a source all build. The routed legacy route set still matches the fixed template sample
  for sample.
- Audio: each new target has a known-source test that proves the audible response at a known
  depth; depth changes stay sample-accurate; route-set changes install at a block boundary.
- Allocation guard: plan build is off the audio thread; the prepared plan and install remain
  allocation-free on the callback path.
- Patch: v2 → v3 migration, v3 round-trip, zero-depth omission, duplicate rejection and
  factory-bank equivalence.
- Page: headless route-add/remove/type checks, patch apply with and without a route change,
  and the existing keyboard/MIDI/analysis tests.

### 6.2 Helm reference measurement

Helm is a behavioural reference, not a dependency. The pinned commit
(`abdedd527e6e1cf86636f0f1e8a3e75b06ed166a`) can be compiled out-of-tree from `mopo/src`,
`src/synthesis` and `src/common/helm_common.cpp` without JUCE; a small offline harness can
render its engine to WAV. A planning-pass feasibility check built that harness and rendered a
48 kHz sine fixture successfully. The harness is not part of this repository.

For each target slice, render a matched fixture once through Helm and once through vn-core:

- oscillator waveforms and unison/detune, sub and noise levels;
- filter response at matched cutoff/Q/style/blend;
- envelope timing and modulation depth;
- LFO waveforms/rates and step/arpeggio timing;
- effect impulse/noise responses where the targets overlap.

The comparison records peak/RMS, fundamental and harmonic power, onset/decay timing and
measured filter curves. It is expected to show differences because the Rust oscillators use
floating-point band-limiting, the filters/effects are this crate's own algorithms and the
unison normalisation is deliberately different. The purpose is to find bugs, set documented
tolerances and keep changes honest—not to claim bit identity. No Helm source, patch, skin or
GPL asset is committed, and no CI job requires Helm.

**R4b result.** The fixture set, parameters, measured tables and tolerances are in
[`AUDIO-HELM.md`](AUDIO-HELM.md). Eighteen fixtures cover single-voice waveforms, unison, sub
and noise levels, 24 dB low-pass and high-pass filter curves, the ADSR envelope, LFO and step modulation,
the amplitude-envelope source, and the five effects. The measurements record the expected
oscillator/envelope-law differences, the unison normalisation difference, the filter's
high-frequency divergence, the reverb input-gain difference (`0.25` versus Helm's `0.015`) and
the formant gain/partial differences. The arpeggiator is out of this engine-level set because
it is clocked on the control side.

## 7. Work order

1. **R1 — route contract and plan input. Done.** Source/target registries, route validation,
   route-aware voice matrix, the shared-matrix kind/capacity scaffold and patch version 3
   migration. Existing targets only. The sound of the legacy route set is identical.
2. **R2 — voice targets. Done.** Oscillator pitch/level/shape/feedback, filter resonance and
   modulation inputs, and per-voice LFO rate/amplitude are implemented with node tests and the
   routed allocation guard.
3. **R3 — shared targets. Done.** Shared matrix, shared performance source, shared LFO and
   master gain targets, and the thirteen effect target inputs. The UI routes shared targets
   only from mono sources.
4. **R4 — remaining sources and evidence. Done.** R4a added `amp_envelope` as a source with
   cycle rules and control-level readback. R4b recorded the Helm reference fixture set and the
   measured deltas in [`AUDIO-HELM.md`](AUDIO-HELM.md).
5. **F1 — instrument features. Done.** Formant per-band tuning and X/Y pad; per-voice waveform
   trace with block-rate poly-LFO history; destination overlays via the selected-destination
   panel. The formant tuner offsets are not new matrix targets (X/Y remain the routed pair).
6. **M1 — MIDI. Done.** MPE zones, a separate timbre source (CC 74), typed RPN bend-range and
   zone-configuration data entry and the hardware-capture row; the keyboard remains clickable
   and the plugin host stays out of scope. Limits: one global bend range and session-only zone
   configuration.
7. **U1 — mockup-parity pass.** Only after the routing/target and instrument slices. The
   starting checklist is in section 8; the execution plan is in
   [`AUDIO-UI-PLAN.md`](AUDIO-UI-PLAN.md).

Each slice keeps the gate green, adds tests and a benchmark where the render path changes, and
records the current limits rather than hidden behaviour.

## 8. Mockup-parity checklist (for the later U1 pass)

The Synth page shares the mockup's vocabulary but is not a pixel match. When the UI pass
starts, treat these as the delta list:

- top instrument bar: patch mark/name/meta, patch browser button, output scope, volume/BPM/
  voices controls and the arp switch (the app currently has a patch card and master row);
- four-column grid with the mockup's card order and grouping, against today's three
  `ui.columns(3)` layout;
- a separate **Extra modulation** card for source buttons and live readouts, against the
  current source chips inside the matrix card;
- the compact five-row effects rail, against today's full effects card;
- the matrix presentation (table, depth bars, row highlights) joined to the new route editor;
- the Voice · Analysis card, which the mockup does not show: decide whether it moves into an
  analysis strip or the mockup gains a card;
- page chrome: the mockup has no page header/tabs/footnote, while the app has its host frame
  and now offers only the Synth tab; the older Signal and Analysis views remain in code for a
  later tab, and the host header stays outside the mockup's panel;
- the bottom 50/50 Voice · Dynamics / keyboard row (already shared), the four-octave keyboard
  C3–B6, the Hold latch and the MIDI/MPE controls in the keyboard card;
- palette, typography, spacing, card radii and minimum widths, plus a running-window capture
  of the Synth tab to compare against [`mockups/audio-helm.png`](mockups/audio-helm.png).

The pass is not done until the Synth tab is checked at the mockup's width, at a narrow width,
with the headless tests and with a real-window capture. The mockup is the visual target; the
engine remains the source of truth for every control.
