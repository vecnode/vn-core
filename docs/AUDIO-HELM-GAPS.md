# Helm port gap register

**Status (2026-12-17):** the Helm reference remains a measurement and behaviour target, not a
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

## E — engine and DSP parity gaps

These are measured or recorded behaviour differences, not missing UI controls. They are the
next sound-parity work.

| ID | Gap | Current vn-core | Helm target / evidence | Priority |
| --- | --- | --- | --- | --- |
| E1 | Envelope decay and release law | Decay and release are linear toward their targets. With the same 200 ms decay / 150 ms release, decay-to-sustain is 170 ms vs Helm 71 ms and release-to-−40 dB is 77 ms vs Helm 125 ms. | Helm uses exponential decay/release; onset and sustain already agree within about 2.3 ms and 0.0 dB. Measured in [`AUDIO-HELM.md`](AUDIO-HELM.md) §3.3. | High |
| E2 | Filter response above cutoff | Pass-band and first roll-off agree within 1.13 dB through H3, but the 24 dB low-pass keeps up to about 15 dB more energy at H9–H10; high-pass differs up to 5.5 dB at H10. | Helm's filter continues to fall; the difference is recorded as a filter-algorithm difference. [`AUDIO-HELM.md`](AUDIO-HELM.md) §3.2. | High |
| E3 | Reverb wet gain | The input is scaled by `0.25`; the wet reverb is about 24.4 dB louder than Helm's `FIXED_GAIN = 0.015`. The relative decay shape is already close (0.6 dB apart). | Match Helm's input gain or add a documented Helm-compatible wet-gain mode. [`AUDIO-HELM.md`](AUDIO-HELM.md) §3.5. | High |
| E4 | Formant absolute gain and partials | Peak is 0.42 where Helm reaches its 2.1 hard clamp; RMS is 0.253 vs Helm 1.855; H5/H1 is −46.3 dB vs Helm −26.7 dB, while H2/H1 and H3/H1 are within about 3 dB. | Reproduce the Helm formant gain/partial shape or provide a measured compatibility mode. [`AUDIO-HELM.md`](AUDIO-HELM.md) §3.5. | High |
| E5 | Unison normalisation | Applies `1/unison`; the five-voice saw fixture is 0.269 RMS and 0.993 peak where Helm clamps to 2.1 peak and 0.758 RMS (+9 dB RMS, +6.5 dB peak). | Helm's unison gain/clamp behaviour. Kept visible rather than hidden by a tolerance. [`AUDIO-HELM.md`](AUDIO-HELM.md) §3.1. | Medium |
| E6 | Oscillator peak normalisation | Band-limited single voices peak near 1.0 where Helm's fixed-point square/saw peak at 1.19/1.17; RMS and H2–H5 agree within 0.1 dB. | Decide whether Helm's peak shape is part of the target or keep the current band-limited normalisation. [`AUDIO-HELM.md`](AUDIO-HELM.md) §3.1. | Low |
| E7 | Stutter envelope variation | Level agrees within 0.16 dB; the 10 ms RMS-envelope variation is 18% smaller than Helm. | Match the roughness when the stutter algorithm is next touched. [`AUDIO-HELM.md`](AUDIO-HELM.md) §3.5. | Low |
| E8 | Audio-rate arpeggiator and transport | `Arpeggiator` is a pure held-note order generator; the page clocks it on the control side and schedules notes through the allocator. An extreme rate or a stalled UI can make a note late. | An audio-rate transport/arpeggiator node; the step sequencer is already sample-rate. [`AUDIO-SYNTH.md`](AUDIO-SYNTH.md) §5. | High |
| E9 | Helm polyphonic voice-steal legato | `VoiceMode::Legato` is a mono mode. When a polyphonic voice is stolen, the replacement retriggers its envelopes/LFOs. | Helm's Legato setting: when stealing in polyphony, only pitch changes and envelopes/LFOs remain where they are. [Manual, "Keyboard Response"](https://tytel.org/static/docs/helm_manual.pdf) p. 31. | Medium |
| E10 | Aftertouch fallback | If no aftertouch arrives, the aftertouch source stays at zero. | Helm uses the pressed velocity as the aftertouch value on non-aftertouch keyboards. [Manual, "Keyboard"](https://tytel.org/static/docs/helm_manual.pdf) p. 24. | Medium |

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
