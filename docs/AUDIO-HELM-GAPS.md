# Helm port gap register

**Status (2026-12-17):** E1–E10 are implemented on `dev` after the 0.5.6 release and are
guarded by `crates/vn-audio/tests/helm.rs`; the remaining register starts at the control,
patch, UI and host rows. The Helm reference remains a measurement and behaviour target, not a
dependency. This file is the complete register of what Helm has or does that the pure safe
real-time Rust port does not yet implement or does not yet match. The UI-only remaining list is
[`AUDIO-HELM-PARITY.md`](AUDIO-HELM-PARITY.md); the execution order for those UI rows is
[`AUDIO-UI-PLAN.md`](AUDIO-UI-PLAN.md). The measured-engine record is
[`AUDIO-HELM.md`](AUDIO-HELM.md), and the current engine contract is
[`AUDIO-SYNTH.md`](AUDIO-SYNTH.md).

Sources checked for this register: the Helm feature list in the
[Helm README](https://github.com/mtytel/helm#features) and the official
[Helm manual](https://tytel.org/static/docs/helm_manual.pdf). No Helm source, skin, preset or
other GPL asset is copied into this repository.

## Already matched (not gaps)

The port already covers the Helm essentials that the later work builds on: 32-voice polyphony;
two oscillators with 12 waveforms, 15-voice unison, detune, spread, harmonize, transpose/tune,
cross-modulation, hard sync, feedback and saturation; sub oscillator with shuffle and octave
down; white noise; 12/24 dB low/band/high-pass filters, blends and low/band/high shelves;
three envelopes with delay/hold/curve plus A/D/S/R; two mono LFOs and one polyphonic LFO; a
32-step sequencer; the five effects (distortion, delay, reverb, formant, stutter); the five
arpeggiator orders with gate and octaves; MIDI notes, velocity, channel and polyphonic
aftertouch, mod wheel, pitch wheel, RPN data entry, MPE zones/timbre and typed MPE/routing;
portamento Off/Auto/On; a clickable four-octave keyboard; output peak/scope metering; and the
`Init` state. The factory-bank test checks every preset for a velocity-to-amplitude route and a
buildable Synth graph.

## E — engine and DSP parity gaps (resolved)

E1–E10 were the next sound-parity work after 0.5.6 and are now implemented. The fixture
measurements below are in `crates/vn-audio/tests/helm.rs`; the recorded Helm values are in
[`AUDIO-HELM.md`](AUDIO-HELM.md).

| ID | Gap | Resolved behaviour (vn-core now) | Evidence | Priority |
| --- | --- | --- | --- | --- |
| E1 | Envelope decay and release law | Decay and release are Helm's exponential law: over the stated time the distance to sustain (or zero) shrinks to `1/256`; attack stays linear. | Fixture: onset 53.0 ms, decay-to-+1 dB 71.0 ms, release-to-−40 dB 125.0 ms, sustain 0.3538 RMS (Helm 51.7 / 71.0 / 124.9 / 0.3536). | Done |
| E2 | Filter response above cutoff | The 24 dB low/high/band responses are Helm's square-root-resonance two-stage state-variable chain with the inter-stage soft clip; they keep falling above the cutoff. | Fixture: LP24 H1–H10 and HP24 H1–H10 match Helm within 0.1 dB (LP24 H1 −0.26 dB, H10 −71.80 dB; Helm −0.26 / −71.65). | Done |
| E3 | Reverb wet gain | Wet input uses Helm's `0.015` gain and the dry/wet control is an equal-power crossfade. | Fixture: peak 0.6409, RMS 0.0853 (Helm 0.6281 / 0.0874). | Done |
| E4 | Formant absolute gain and partials | Helm's vowel tables (MIDI centres, decibel band gains, total output decibels), gained band-pass biquads and total gain are in the node. | Fixture: peak 2.1000, RMS 1.8559, H5/H1 −26.75 dB, H6/H1 −27.55 dB (Helm 2.1 clamp, 1.8551, −26.7, −27.3). | Done |
| E5 | Unison normalisation | Unison gain follows Helm's `1 / sqrt(floor(voices / 2) + 1)` table, and the voice graph ends in Helm's ±2.1 master hard clip. | Fixture: five-voice saw RMS 0.7596, peak 2.1000 (Helm 0.7578, 2.1). | Done |
| E6 | Oscillator peak normalisation | Kept the band-limited single-voice normalisation as the deliberate target: RMS and partials match Helm; Helm's fixed-point Gibbs peak is not copied. | Fixture: saw peak 1.0048, square 1.0350 with RMS within ±0.5 dB of Helm's; Helm's peaks are 1.17/1.19. | Decision recorded |
| E7 | Stutter envelope variation | The stutter follows Helm's capture/loop clock and cosine window, including the capture pass. | Fixture: 10 ms RMS-envelope mean 0.6456 and deviation 0.1449 (Helm 0.6449 / 0.1467); level 0.6617 vs 0.6614. | Done |
| E8 | Audio-rate arpeggiator and transport | `ArpeggiatorNode` owns the sample-rate step clock and its own voice allocator; it emits note events through the graph's new generated-event path before the voices run. The app sends held-note changes and targets only; the page no longer clocks notes. | `ArpeggiatorNode` + `Processor::drain_generated_events` tests; the no-allocation full synth test drives the node in a block. | Done |
| E9 | Helm polyphonic voice-steal legato | `VoiceMode::Legato` now uses the polyphonic allocator; a held voice reused or stolen in legato keeps its envelopes and per-voice LFO (the assignment carries `legato: true`). | Allocator tests cover free/released/held steals and same-note remain; the voice atlas skips the LFO reset on a legato assignment. | Done |
| E10 | Aftertouch fallback | A note-on seeds the voice signal's aftertouch with the pressed velocity; a later pressure event overrides it. | Voice test covers the fallback and the existing aftertouch override/clamp test. | Done |

## C — control, MIDI and performance gaps

| ID | Gap | Current vn-core | Helm target | Priority |
| --- | --- | --- | --- | --- |
| C1 | MIDI Learn | No MIDI-controller assignment or learn state; controllers are parsed for the fixed MIDI/MPE behaviour. | Right-click a knob/slider → **Learn MIDI Assignment** → move a MIDI control to map it; then changes drive that control. [Manual, "MIDI Learn"](https://tytel.org/static/docs/helm_manual.pdf) p. 4. | Medium |
| C2 | Multiple MIDI inputs | The worker opens one MIDI input port at a time through `midir`; the app has one selected input. | Helm can select multiple active MIDI inputs and receive from them together. [Manual, "Active MIDI Inputs"](https://tytel.org/static/docs/helm_manual.pdf) p. 28. | Medium |
| C3 | MIDI input hot-plug/reconnect | Refresh lists ports and Connect opens the selected port; a disconnect leaves no automatic retry. | Helm's active-input list reflects current inputs; a future port layer should reconnect/re-enumerate without user action. | Low |
| C4 | Virtual keyboard range shift | Fixed four-octave C3–B6 keyboard; no range arrows. | Helm's left/right arrows shift the virtual keyboard. [Manual, "Virtual Keyboard"](https://tytel.org/static/docs/helm_manual.pdf) p. 31. | Low |
| C5 | Enumerated modulation targets | The route contract deliberately exposes continuous audio-rate targets; waveform, unison count, octave, sync, filter type/form, LFO waveform, tempo/retrigger and pattern selections are control-rate and cannot be routed. | No confirmation that Helm exposes every enumerated control as a modulation target. If it does, a separate control-rate route contract is required; do not quantise an audio-rate input. [Routing contract](AUDIO-ROUTING.md) §3.3. | Evaluate |
| C6 | MIDI 1.0 system/common messages | Notes, pressure, CC, pitch bend, RPN 0/6 and CC 74 are handled. SysEx is skipped; there is no MIDI clock/transport/MTC or full program-change/edit protocol. | Helm's published feature list and manual do not claim a MIDI clock/transport implementation; record this as a vn-core limit for future MIDI work rather than a confirmed Helm gap. | Later |

## P — patches, banks and persistence gaps

| ID | Gap | Current vn-core | Helm target | Priority |
| --- | --- | --- | --- | --- |
| P1 | Helm patch import/export | Patches are vn-core `SynthPatch` JSON (version 3). `.helm` import is not implemented and is currently an explicit non-goal in the routing contract. | Helm can export the current patch as a `.helm` file and load it later. [Manual, "Mini Patch Browser"](https://tytel.org/static/docs/helm_manual.pdf) p. 26. | Later |
| P2 | Helm bank import/export and hierarchy | One user bank plus the embedded 24-patch factory bank; no banks/folders or `.helmbank` file. | Banks contain folders; `.helmbank` files can be imported and exported; folders can be selected for browsing. [Manual, "Patch Browser Panel"](https://tytel.org/static/docs/helm_manual.pdf) p. 29. | Later |
| P3 | Patch metadata | No author, bank or licence fields; Save replaces by name. | Patch Info shows author, bank and licence; **Save Patch As** saves to another file. [Manual, "Patch Info"](https://tytel.org/static/docs/helm_manual.pdf) p. 29. | Later |
| P4 | Mini patch-browser navigation | Patch name, Browse and Save only; no previous/next patch arrows and no right-click **Load Init Patch**. | Advance/back by arrows; Save, Export and Browse; right-click patch information loads the Init Patch. [Manual, "Mini Patch Browser"](https://tytel.org/static/docs/helm_manual.pdf) p. 26. | Later |
| P5 | Full-window patch browser | A compact centered modal (recently moved to the shared modal header); no bank/folder columns or patch info. | A large patch-browser panel; this is UI row H12 in [`AUDIO-HELM-PARITY.md`](AUDIO-HELM-PARITY.md). | UI plan |

## U — remaining UI and interaction gaps

The ordered H1–H14 table is in [`AUDIO-HELM-PARITY.md`](AUDIO-HELM-PARITY.md) and
[`AUDIO-UI-PLAN.md`](AUDIO-UI-PLAN.md): separate effect/LFO cards, Keyboard Mod, per-control
modulation, envelope shape, oscillator display, top bar, centered headers, footer split,
secondary extras, full-window browser, focus mode and a neutral skin.

The following Helm interactions are not in that H table and are still missing:

| ID | Gap | Current vn-core | Helm target | Priority |
| --- | --- | --- | --- | --- |
| U1 | Waveform selector gesture | Waveform is a dropdown field. | Left click advances the waveform and right click goes to the previous waveform. [Manual, "Waveform selector"](https://tytel.org/static/docs/helm_manual.pdf) p. 6. | Low |
| U2 | Module power buttons | Effect bypass switches exist; not every Helm module that has a power toggle exposes one. | Some modules have a power button in their top-left that turns the module off/on. [Manual, "Turn a Module On and Off"](https://tytel.org/static/docs/helm_manual.pdf) p. 4. | Medium |
| U3 | Direct modulation-drag workflow | The page uses the matrix/source manager; per-control mapping is a planned H4 item. | Click the modulation-source logo, see the green compatible-control overlay, click/drag to map, double-click to remove, right-click for the removal menu. [Manual, "How to Map Modulation"](https://tytel.org/static/docs/helm_manual.pdf) p. 19. | UI plan H4 |
| U4 | Info-panel extras | Device, sample-rate, buffer and MIDI input controls exist. No graphics-animation toggle, window-size percentage or update check. | Info panel has **Animate Graphics**, **Check for Updates**, a window-size percentage, audio output, sample rate/buffer and active MIDI inputs. [Manual, "Info Panel"](https://tytel.org/static/docs/helm_manual.pdf) pp. 27–28. | Low |
| U5 | Patch browser bank/folder columns | Single searchable list, with delete; no banks, folders or patch info. | Banks → folders → patches with patch info. [Manual, "Patch Browser Panel"](https://tytel.org/static/docs/helm_manual.pdf) p. 29. | UI plan H12 |

## X — host and product gaps (currently out of scope)

These are Helm features that are missing from the port but are recorded as deferred product
decisions rather than engine defects.

| ID | Gap | Current vn-core | Helm target | Status |
| --- | --- | --- | --- | --- |
| X1 | Plugin formats | Standalone window only; no VST2/VST3/AU/AAX/LV2 plugin build, state export or host automation. | Helm runs standalone and as LV2/VST/AU/AAX. [Helm README](https://github.com/mtytel/helm#helm) | Out of scope in [`AUDIO-ROUTING.md`](AUDIO-ROUTING.md). |
| X2 | Update checker | No network check in the audio path or the standalone UI. | Helm's **Check for Updates** option. [Manual, "Info Panel"](https://tytel.org/static/docs/helm_manual.pdf) p. 27. | Out of scope; keep `vn-net` separate. |
| X3 | Helm source/assets/skin | No Helm GPL source, graphics, presets or skin are copied; vn-core uses its own theme and fonts. | Helm's visual identity. | Deliberate boundary; only geometry/behaviour are ported. |

## V — verification gaps for next versions

| ID | Gap | Current coverage | Next verification |
| --- | --- | --- | --- |
| V1 | Hardware MIDI capture | MIDI is tested through the parser, typed RPN data entry, injected hex and unit tests; no hardware capture is in the automated suite. | Record a hardware MIDI capture outside CI and document the device/driver/date. |
| V2 | Complete oscillator alias table | Sine, saw, square and triangle are measured at 44.1/48/96 kHz; the full step/pyramid alias table is not recorded. | Add the remaining waveform/sample-rate fixtures at the next oscillator change. |
| V3 | Helm arpeggiator fixture | The arpeggiator has ordering/octave tests but is not in the engine-level Helm fixture set. | Add a recorded Helm arpeggiator fixture when the audio-rate arpeggiator work starts. |
| V4 | Physical monitor scaling | Headless 100/125/150/200% scale tests and a 150% real-window capture exist; a physical 100/125% monitor pass is not automated. | Run one manual physical-scale pass per release. |
| V5 | Helm patch/bank compatibility | No `.helm` or `.helmbank` reader/writer exists, so no compatibility fixtures. | Add real Helm patch/bank fixtures only after the importer is approved and licensed work is possible. |

## Recommended order for next versions

1. **Sound parity first:** E1, E2, E3, E4, then E5/E6/E7 as their algorithms are touched; add
   the measured fixtures before changing the math.
2. **Playability parity:** E9, E10, E8, C1, C2 and C4, with headless tests for note-on/off,
   aftertouch fallback, voice stealing and MIDI learn while the render path stays allocation-
   and lock-free.
3. **Preset parity:** P1–P4, then the full-window browser P5/U5. Keep the vn-core JSON bank as
   the default; a Helm-compatible reader/writer is a separate, explicitly tested layer.
4. **UI parity:** complete H1–H14 and the remaining interaction rows U1–U4.
5. **Host/product work:** X1–X3 only after a deliberate scope decision.

## Non-negotiable boundaries for the Rust port

- `unsafe_code = "forbid"`; no engine dependency on a device backend, network, file system or
  platform.
- The render path must not allocate, lock, log or block; all graph preparation, patch parsing
  and Helm-format conversion stays control-side.
- The target table and graph installation remain control-side operations; a refused install
  is counted, not retried in the callback.
- UI/control additions remain descriptor-bound and accessible and keep the responsive
  fallbacks.
- Helm remains a behavioural/measurement reference; no GPL source, assets or presets enter the
  repository.
