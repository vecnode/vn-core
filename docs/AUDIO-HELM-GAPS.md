# Helm port gap register

**Status (2026-12-18):** the Helm port is closing. E1–E10 (sound/DSP parity), U1–U5 and the
H1–H14 interface rows are implemented on `dev`; the sound-parity fixtures are in
`crates/vn-audio/tests/helm.rs`, and the interface captures are refreshed. The Signal Deck
interface (signal rail, selected-source Modulation monitor, optional focus mode and the keyboard
range arrows) is now the shipped Synth surface; the shell rail stays visible by default so the
other pages remain reachable. C4 is delivered with it, and the control/MIDI rows C1–C3 are
now implemented (C5 to evaluate, C6 later). The patch rows P1–P4 are delivered in the
application host: `.helm`/`.helmbank` exchange, stored author/folder/licence metadata and the
mini patch navigation. What remains in this register is the verification gaps V1–V5 below and
the host/product rows X1–X3, which stay out of scope until a deliberate decision. C1–C3 have
code and headless tests only: this development machine has no audio device and no MIDI input,
so V1's hardware capture is still open and the UI says so. Helm exchange is best-effort (see
“Helm exchange limits” below), not a claim of bit-for-bit compatibility. The Helm reference
remains a measurement and behaviour target, not a dependency. The UI difference list is closed in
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
| C1 | MIDI Learn | Delivered: any right-click control with a modulation target offers **Learn MIDI Assignment**; the next CC is bound to that target, replaces an older binding to the same controller or target, and drives the control through the target descriptor's range and scale. Bindings are session-only. Tests drive the same MIDI parser used by the hex field. | Right-click a knob/slider → **Learn MIDI Assignment** → move a MIDI control to map it; then changes drive that control. [Manual, "MIDI Learn"](https://tytel.org/static/docs/helm_manual.pdf) p. 4. | Done |
| C2 | Multiple MIDI inputs | Delivered: the input selector is multi-select; the action carries port names and the worker opens them together, merging their bytes through one parser. The selected-chip UI and tests cover two or more inputs. | Helm can select multiple active MIDI inputs and receive from them together. [Manual, "Active MIDI Inputs"](https://tytel.org/static/docs/helm_manual.pdf) p. 28. | Done |
| C3 | MIDI input hot-plug/reconnect | Delivered: the worker wakes on a two-second timeout, re-enumerates MIDI ports, reopens selected inputs that return by name and drops missing connections; the page retains a missing selection so it reconnects when the device returns. | Helm's active-input list reflects current inputs; a future port layer should reconnect/re-enumerate without user action. | Done |
| C4 | Virtual keyboard range shift | Delivered: the Keyboard card's left/right arrows shift a fixed four-octave range from C-1–B2 through C5–B8 (default C3–B6), updating the visible range and header metadata. | Helm's left/right arrows shift the virtual keyboard. [Manual, "Virtual Keyboard"](https://tytel.org/static/docs/helm_manual.pdf) p. 31. | Done |
| C5 | Enumerated modulation targets | The route contract deliberately exposes continuous audio-rate targets; waveform, unison count, octave, sync, filter type/form, LFO waveform, tempo/retrigger and pattern selections are control-rate and cannot be routed. | No confirmation that Helm exposes every enumerated control as a modulation target. If it does, a separate control-rate route contract is required; do not quantise an audio-rate input. [Routing contract](AUDIO-ROUTING.md) §3.3. | Evaluate |
| C6 | MIDI 1.0 system/common messages | Notes, pressure, CC, pitch bend, RPN 0/6 and CC 74 are handled. SysEx is skipped; there is no MIDI clock/transport/MTC or full program-change/edit protocol. | Helm's published feature list and manual do not claim a MIDI clock/transport implementation; record this as a vn-core limit for future MIDI work rather than a confirmed Helm gap. | Later |

## P — patches, banks and persistence gaps

| ID | Gap | Current vn-core | Helm target | Priority |
| --- | --- | --- | --- | --- |
| P1 | Helm patch import/export | Delivered: the Mini Patch Browser's **Export** and the browser's **Export .helm** write the current `SynthPatch` as a Helm JSON document; **Import .helm** loads one into the controls. The path is typed in a file modal (relative paths resolve under the user's home folder). Conversion is in the control-side host module, not the audio callback. | Helm can export the current patch as a `.helm` file and load it later. [Manual, "Mini Patch Browser"](https://tytel.org/static/docs/helm_manual.pdf) p. 26. | Done |
| P2 | Helm bank import/export and hierarchy | Delivered: `.helmbank` is a ZIP of `.helm` documents; import parses every document before an atomic merge into the user bank and uses the entry's folder path (falling back to `folder_name`) as the stored patch folder. The browser groups user patches by their stored folder; export writes `User Patches/<folder>/<name>.helm`. | Banks contain folders; `.helmbank` files can be imported and exported; folders can be selected for browsing. [Manual, "Patch Browser Panel"](https://tytel.org/static/docs/helm_manual.pdf) p. 29. | Done |
| P3 | Patch metadata | Delivered: author, licence and save folder are stored in `SynthPatch`, editable in Patch info, and exported as `author`, `license` and `folder_name`. The bank line distinguishes factory, user and both. Saving under a changed patch name is the Save As path. | Patch Info shows author, bank and licence; **Save Patch As** saves to another file. [Manual, "Patch Info"](https://tytel.org/static/docs/helm_manual.pdf) p. 29. | Done |
| P4 | Mini patch-browser navigation | Delivered: previous/next patch arrows wrap through the catalogue, **Init** loads the default patch, **Export** writes a `.helm` file and the browser carries the bank/folder/meta exchange. | Advance/back by arrows; Save, Export and Browse; right-click patch information loads the Init Patch. [Manual, "Mini Patch Browser"](https://tytel.org/static/docs/helm_manual.pdf) p. 26. | Done |
| P5 | Full-window patch browser | Delivered: the browser is window-sized with Banks, Folders, Patches and Patch info columns (H12/U5). | Delivered; the UI difference list is closed. | Done |

### Helm exchange limits

The Helm reader/writer is an exchange layer for the common control set; it is not a claim that
every vn-core extra or every Helm modulation is represented. The native vn-core JSON bank remains
the default, and no Helm source, skin, preset or other GPL asset is copied into the repository.

- **Base controls:** the two oscillators, sub/noise levels, waveforms, transpose/tune, unison
  voices/detune and harmonize, cross modulation, feedback, filter cutoff/resonance/blend/style/
  shelf/drive/keytrack/envelope depth, envelopes, the three LFOs (waveform, rate, amplitude,
  sync/tempo/retrigger), step sequencer, arpeggiator and the five effects are converted. Helm's
  raw volumes and cutoff are converted to linear gain, Hz and Q; envelope seconds become
  milliseconds; free frequencies are `2^x`; Helm's BPM (beats per second) becomes BPM.
- **Not represented:** oscillator spread, hard sync, pulse width, oscillator saturation, the
  secondary oscillator ratio, and the sub oscillator's waveform choices beyond Helm's five (a
  Pulse maps to Square); the notch response is approximated by Helm's band blend; envelope
  delay/hold/curve; the formant per-band tuner tables; DC blocker state; and the LFO phase (a
  negative Helm amplitude becomes a 50% phase shift on import, and a phase of 50% or more is
  exported as negative amplitude). vn-core's extra LFO shapes 11/12 (not in Helm) are omitted
  on export. A vn-core Mono voice mode exports as Helm polyphony one; Legato maps to Helm's
  `legato` flag.
- **Modulation:** route amounts are converted per target from Helm's displayed units to this
  engine's normalized depth; envelope times, cutoff, Q, LFO rates and feedback ranges use the
  conversion constants in the host module. Sources that Helm exposes only with suffixes
  (`*_phase`, `*_amp`, `step_sequencer_step`, `peak_meter`) and targets this engine does not
  route (`amp_gain`, envelope delay/hold/curve, master volume, delay frequency, stutter rate and
  resample rate) are omitted. The reverse also applies: vn-core's Gate, PitchBend, Timbre
  sources and its `AmpGain`, delay-time and stutter-rate targets are not emitted.
- **Ranges:** values that exceed the receiving engine's range are clamped (for example Helm's
  64 Hz LFO range against this engine's 20 Hz, Helm's 16 Q against the 10 Q UI range, and
  portamento above half a second). The exchange is therefore a compatible control-set mapping,
  not a promise of sample-identical or even identical modulation response at the extremes.
- **Files:** the UI uses a path field in a modal rather than a native file picker. A `.helmbank`
  is read as a ZIP and merged into the single user bank; its bank-name folders are not turned
  into separate vn-core banks. Imports are session actions: an individual `.helm` load must be
  saved to become a user patch, while a bank import is merged and saved atomically.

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
| U4 | Info-panel extras | The Synth patch bar's Info button opens the Info panel with **Animate Graphics**, window-size percentage and 100/125/150/200% presets, audio output, sample rate/buffer, device actions, active MIDI inputs and the MIDI/MPE diagnostics (zones, RPN bend range, hardware capture and the hex field). **Check for Updates** is present but disabled: it is X2, deliberately out of scope so `vn-net` stays separate. | `synth_info_panel` page test; `AudioUi::wants_animation` returns the shell to its quiet repaint cadence when animation is off. |
| U5 | Patch browser bank/folder columns | The browser is a window-sized four-column modal: Banks (Factory/User with counts), Folders (multi-select), Patches (search and Delete), and Patch info (name, bank, folder, read-only state, editable save folder, author and licence). Factory folders are the presentation grouping Pads/Leads/Bass/Keys/Rhythmic; user patches are grouped by their stored folder (default Saved). A Helm exchange row imports/exports `.helm` and `.helmbank`. | `PatchEntry`/`PatchBank` and `patches::catalogue`; the host tests mark factory, user and shadowed entries and check stored user folders; the page tests check both banks, folders, metadata and the exchange buttons. |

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
| V1 | Hardware MIDI capture | MIDI is tested through the parser, typed RPN data entry, injected hex, MIDI Learn and multi-input tests; C2/C3's port enumeration and reconnect loop are code-tested but no hardware capture is in the automated suite (this machine has no MIDI input). | Record a hardware MIDI capture outside CI and document the device/driver/date. |
| V2 | Complete oscillator alias table | Sine, saw, square and triangle are measured at 44.1/48/96 kHz; the full step/pyramid alias table is not recorded. | Add the remaining waveform/sample-rate fixtures at the next oscillator change. |
| V3 | Helm arpeggiator fixture | The arpeggiator has ordering/octave tests and an audio-rate node, but it is not in the engine-level Helm fixture set. | Add a recorded Helm arpeggiator fixture from a licensed/provenance-approved run. |
| V4 | Physical monitor scaling | Headless 100/125/150/200% scale tests and a 150% real-window capture exist; a physical 100/125% monitor pass is not automated. | Run one manual physical-scale pass per release. |
| V5 | Helm patch/bank compatibility | The `.helm`/`.helmbank` reader/writer is implemented and tested with original synthetic fixtures and a round-trip. Real Helm patch/bank fixtures are not committed; Helm assets need licensing/provenance approval. | Add real Helm patch/bank fixtures only after approval, using the recorded checksum and attribution. |

## Recommended order for next versions

1. **Verification parity:** close V1 (hardware MIDI capture; it is the only way to verify C1–C3
   on a physical device), V2 (remaining oscillator/sample-rate fixtures), V3 (a licensed Helm
   arpeggiator fixture) and V4 (manual physical-scale pass). V5 now has synthetic coverage; add
   licensed Helm fixtures after approval.
2. **Playability limits:** C1–C3 are delivered with headless tests; evaluate C5 (enumerated
   modulation targets) and keep C6 as a later MIDI limit. The render path remains allocation-
   and lock-free.
3. **Preset parity:** P1–P4 are delivered through the application's Helm exchange layer and
   stored patch metadata. The native vn-core JSON bank remains the default; the exchange layer
   keeps its limits recorded above. P5/U5 (the full-window patch browser) is delivered.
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
