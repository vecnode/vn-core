# Helm port gap register

**Status (2026-12-18):** the Helm port is closing. E1–E10 (sound/DSP parity), U1–U5 and the
H1–H14 interface rows are implemented on `dev`; the sound-parity fixtures are in
`crates/vn-audio/tests/helm.rs`, and the interface captures are refreshed. The Signal Deck
interface (signal rail, selected-source Modulation monitor, optional focus mode and the keyboard
range arrows) is now the shipped Synth surface; the shell rail stays visible by default so the
other pages remain reachable. C4 is delivered with it; what remains
in this register is the control/MIDI rows (C1–C3; C5 to evaluate, C6 later), the patch rows
(P1–P4; P5 is delivered as H12/U5), the verification gaps V1–V5 below, and the host/product
rows X1–X3, which stay out of scope until a deliberate decision. The Helm reference remains a
measurement and behaviour target, not a dependency. The UI difference list is closed in
[`AUDIO-HELM-PARITY.md`](AUDIO-HELM-PARITY.md); the delivered interface plan is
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
| C4 | Virtual keyboard range shift | Delivered: the Keyboard card's left/right arrows shift a fixed four-octave range from C-1–B2 through C5–B8 (default C3–B6), updating the visible range and header metadata. | Helm's left/right arrows shift the virtual keyboard. [Manual, "Virtual Keyboard"](https://tytel.org/static/docs/helm_manual.pdf) p. 31. | Done |
| C5 | Enumerated modulation targets | The route contract deliberately exposes continuous audio-rate targets; waveform, unison count, octave, sync, filter type/form, LFO waveform, tempo/retrigger and pattern selections are control-rate and cannot be routed. | No confirmation that Helm exposes every enumerated control as a modulation target. If it does, a separate control-rate route contract is required; do not quantise an audio-rate input. [Routing contract](AUDIO-ROUTING.md) §3.3. | Evaluate |
| C6 | MIDI 1.0 system/common messages | Notes, pressure, CC, pitch bend, RPN 0/6 and CC 74 are handled. SysEx is skipped; there is no MIDI clock/transport/MTC or full program-change/edit protocol. | Helm's published feature list and manual do not claim a MIDI clock/transport implementation; record this as a vn-core limit for future MIDI work rather than a confirmed Helm gap. | Later |

## P — patches, banks and persistence gaps

| ID | Gap | Current vn-core | Helm target | Priority |
| --- | --- | --- | --- | --- |
| P1 | Helm patch import/export | Patches are vn-core `SynthPatch` JSON (version 3). `.helm` import is not implemented and is currently an explicit non-goal in the routing contract. | Helm can export the current patch as a `.helm` file and load it later. [Manual, "Mini Patch Browser"](https://tytel.org/static/docs/helm_manual.pdf) p. 26. | Later |
| P2 | Helm bank import/export and hierarchy | One user bank plus the embedded 24-patch factory bank; no banks/folders or `.helmbank` file. | Banks contain folders; `.helmbank` files can be imported and exported; folders can be selected for browsing. [Manual, "Patch Browser Panel"](https://tytel.org/static/docs/helm_manual.pdf) p. 29. | Later |
| P3 | Patch metadata | No author, bank or licence fields; Save replaces by name. | Patch Info shows author, bank and licence; **Save Patch As** saves to another file. [Manual, "Patch Info"](https://tytel.org/static/docs/helm_manual.pdf) p. 29. | Later |
| P4 | Mini patch-browser navigation | Patch name, Browse and Save only; no previous/next patch arrows and no right-click **Load Init Patch**. | Advance/back by arrows; Save, Export and Browse; right-click patch information loads the Init Patch. [Manual, "Mini Patch Browser"](https://tytel.org/static/docs/helm_manual.pdf) p. 26. | Later |
| P5 | Full-window patch browser | Delivered: the browser is window-sized with Banks, Folders, Patches and Patch info columns (H12/U5). | Delivered; the UI difference list is closed. | Done |

## U — UI and interaction gaps (resolved)

The ordered H1–H14 table is in [`AUDIO-HELM-PARITY.md`](AUDIO-HELM-PARITY.md) and
[`AUDIO-UI-PLAN.md`](AUDIO-UI-PLAN.md): separate effect/LFO cards, Keyboard Mod, per-control
modulation, envelope shape, oscillator display, top bar, centered headers, footer split,
secondary extras, full-window browser, focus mode and a neutral skin.

U1–U5 were the remaining interaction rows after the E1–E10 engine work. Their delivered
behaviour and evidence are below; the full-window browser layout (H12) and the focus/neutral
chrome items are delivered in the H table as well.

| ID | Gap | Delivered behaviour (vn-core now) | Evidence |
| --- | --- | --- | --- |
| U1 | Waveform selector gesture | Oscillator 1, oscillator 2, sub and LFO waveform selectors are two-gesture controls: a primary click advances, a secondary click goes back, both wrap; arrow/Home/End work when focused. | `ParameterCycler` in `vn-ui`; its unit test covers advance, rewind and wrap; the page test finds the three drawn waveform selectors as accessible controls. |
| U2 | Module power buttons | Every module header carries Helm's top-left power mark. Always-on modules paint a static on mark; the filter and the five effect cards are clickable bypass toggles, and the filter's off state uses the engine's `Off` response and restores the last response when turned back on. The arpeggiator switch is in the instrument bar. | `AudioUi::toggle_filter_power`; the page test covers the header power marks, module hover/accessibility metadata and bypass labels. |
| U3 | Direct modulation-drag workflow | Extra modulation still selects a source and the matrix/manager still offers every route; in addition each modulatable control paints a route badge, a right-click menu connects/disconnects/removes all routes, a drag while a source is selected adjusts that source's depth instead of the control value, and a double click removes the selected source's route. X/Y formant axes carry the same menu. | `ModulationMenu`/`ModulationMenuAction` in `vn-ui`; `apply_modulation_actions` in the page; unit tests cover the menu and drag, the page test covers connect/adjust/disconnect. |
| U4 | Info-panel extras | The Synth patch bar's Info button opens the Info panel with **Animate Graphics**, window-size percentage and 100/125/150/200% presets, audio output, sample rate/buffer, device actions and active MIDI inputs. **Check for Updates** is present but disabled: it is X2, deliberately out of scope so `vn-net` stays separate. | `synth_info_panel` page test; `AudioUi::wants_animation` returns the shell to its quiet repaint cadence when animation is off. |
| U5 | Patch browser bank/folder columns | The browser is a window-sized four-column modal: Banks (Factory/User with counts), Folders (multi-select), Patches (search and Delete), and Patch info (name, bank, folder, read-only state). Factory folders are the presentation grouping Pads/Leads/Bass/Keys/Rhythmic; user patches live in Saved. Author and licence are shown as not stored because P3 metadata is still deferred. | `PatchEntry`/`PatchBank` and `patches::catalogue`; the host test marks factory, user and shadowed entries; the page test checks both banks and folders. |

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

1. **Verification parity first:** E1–E10 sound parity is delivered and measured. Close V2
   (remaining oscillator/sample-rate fixtures), V3 (recorded Helm arpeggiator fixture), V4
   (manual physical-scale pass) and V5 (Helm bank fixtures after approval); V1 needs a hardware
   MIDI capture outside CI.
2. **Playability parity:** C1, C2 and C3 remain (C4 is delivered), with headless tests for
   note-on/off, aftertouch fallback, voice stealing and MIDI learn while the render path stays
   allocation- and lock-free. Evaluate C5 and keep C6 as a later MIDI limit.
3. **Preset parity:** P1–P4. Keep the vn-core JSON bank as the default; a Helm-compatible
   reader/writer is a separate, explicitly tested layer. P5/U5 (the full-window patch browser)
   is already delivered.
4. **UI parity:** H1–H14 and U1–U5 are delivered; the UI difference list is closed.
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
