# Audio UI and widget plan — U1

**Status (2026-12-17): U1.1a–U1.8 delivered on `dev`; the 0.5.6 release candidate is held on
`dev` without a PR or tag at the user's request. U1.8 (Helm widget parity and responsive
density) is delivered with its headless tests and refreshed captures; the remaining rows are
recorded as explicit deferrals in [`AUDIO-HELM-PARITY.md`](AUDIO-HELM-PARITY.md).** This is the execution plan
for the Synth-page mockup-parity pass (U1) and the widget hardening around it. It builds on
[`AUDIO-UI.md`](AUDIO-UI.md), the checklist in [`AUDIO-ROUTING.md`](AUDIO-ROUTING.md) section 8
and the measured engine reference in [`AUDIO-HELM.md`](AUDIO-HELM.md). The current done/missing
widget inventory is [`AUDIO-HELM-PARITY.md`](AUDIO-HELM-PARITY.md).

## Progress

- **U1.1a — parameter-bound knob and headless input (2026-12-17):** `Knob::from_descriptor`
  binds label, range, unit, precision, logarithmic scale and default from the engine
  descriptor; the reference application's knob helper uses it. The knob now has a hover
  tooltip and a right-click "Reset to default" item. `vn_ui_test::step_events` supplies
  pointer/keyboard/modifier events to the headless harness; the knob descriptor and
  right-click tests use it.
- **U1.1b — descriptor-bound selector, slider and switch (2026-12-17):** `ParameterSelector`,
  `ParameterSlider` and `ParameterSwitch` take their label, choices, range, unit, precision,
  scale and pan formatting from `ParameterDescriptor`. The reference application's helper
  functions use them; the pan slider now lives in `vn-ui` instead of the app. Tests cover
  descriptor binding, idle state, pan text and a headless switch click.
- **U1.1c — accessible audio views (2026-12-17):** the preview and editor views and the
  parameter selector report an accessible role and label through egui; the knob, wave,
  filter-response, envelope, LFO, scope, step sequencer, voice-meter, keyboard and selector
  labels are covered by a headless test. `vn-ui-test` enables AccessKit and captures role/
  label pairs in `Drawn::accessible` for future accessibility assertions.
- **U1.1d — interaction hardening (2026-12-17):** shift-fine knob drag is covered by a
  headless test; parameter sliders and the pan slider have a right-click default reset;
  parameter selectors accept arrow/Home/End keys while focused; the knob, selector, slider
  and switch have an explicit enabled state and draw with the disabled treatment when off;
  `parameter_value_text` formats numbers, choices, switches and pan from the descriptor.
  The reference application's choice text uses that shared formatter.
- **U1.2 — shell and top bar (2026-12-17):** the Synth tab now opens with the mockup's
  instrument bar (patch mark/name/meta, Browse/Save, output scope, Volume/BPM/Voices/ARP), uses
  a four-column grid at reference width with two- and one-column fallbacks, uses compact
  `synth_card` frames, and moves Voice · Analysis to a collapsible strip below the grid. The
  Audio page keeps its tab/header chrome; the device actions stay below the bar. Headless tests
  cover the four-column order, the reference/narrow/small widths and the patch-browser popover.
- **U1.3 — instrument cards (2026-12-17):** the oscillator stack is split into separate
  Oscillators, Sub · Mixer and Feedback cards; the filter card now exposes the 1-pole/biquad
  form alongside the response and response curve; the five effects are a compact rail with
  bypass switches and an inspector for the selected node; the arpeggiator card sits below the
  keyboard row; three envelope editors, the three LFOs, the 32-step editor, voice dynamics and
  the keyboard row remain in the surface. Every moved control remains descriptor-bound and
  reachable. Tests cover the split cards, the filter form, the effects inspector selection and
  the four-column grouping.
- **U1.4 — modulation interaction (2026-12-17):** source buttons and live meters moved from the
  matrix card to the mockup's Extra modulation card; selecting a source still highlights its
  matrix rows and the matrix card shows the selected-source state. Each route row gained a ⋮
  menu that removes every route to the same destination, alongside the existing per-row Remove
  and Add route flow. The route editor and plan rebuild semantics are unchanged; destination
  overlays remain tied to F1.
- **U1.5 — effects and patch workflow (2026-12-17):** the effects rail and full per-node
  inspector are in place; the patch browser is searchable and each row offers Delete for user
  patches. Delete is a host action that rewrites the user bank atomically and refuses factory
  names or a missing user patch; Save under an edited name is the Save As path. Factory/local
  shadowing stays in the host bank and the page shows the host's refusal/notice text. No UI
  code touches the bank file.
- **U1.7 — hardening and single-tab Synth page (2026-12-17):** the Audio page now exposes only
  the Synth tab; the older Signal & mixer and Analysis views remain in code and their tests for
  a later tab. Real-window captures at the reference and narrow content widths are stored in
  `docs/screenshots/` and compared with the mockup; a headless 100/125/150% scale guard and an
  accessible-primary-controls test cover the cross-width/DPI/accessibility pass. The headless
  Synth draw loop was measured (1.317 ms/frame at 1360 × 4600, 1.188 ms/frame at 700 × 7600 on
  the 2026-12-17 debug host) and the page histories remain bounded. The mockup delta list and
  current limits are recorded in `AUDIO-UI.md`. A follow-up widget pass restyled the knobs
  (including the second small/amber knob type), toggles, selectors, effects rail, step bars,
  matrix header, modulation-source buttons and keyboard to the mockup's control language
  without removing any control.
- **U1.8 — Helm widget parity and responsive density (2026-12-17):** `ModulationHighlight`
  paints the selected source's signed route depth behind every descriptor-bound destination
  control; selecting a source turns the matrix card into a page-based modulation manager with
  per-route `ModulationSlider` depth strips, add-destination and remove actions; `FormantTuner`
  is the dedicated four-band board beside the XY pad and response; `TextSlider` carries the
  unison counts; the knob/card/column margins clamp before wrapping; and the Synth page is
  checked at 100/125/150/200% and at narrow/tight widths. The reference and narrow captures were
  refreshed. Engine laws and the vn-core visual skin are unchanged.
- **U1.8 follow-up — compact instrument surface (2026-12-17):** the Audio screen is its own
  surface (no shell page heading, no one-tab strip, full-width); on Synth the instrument bar is
  the only top bar, with status chips and device actions in its patch card; the actual Helm
  six-column board starts at 1,050 px of content width; card headers truncate metadata; secondary
  controls (oscillator sync/pulse/saturation/OSC 2 ratio, envelope delay/hold/curve, LFO
  waveform/sync/trigger/phase, step sync/trigger, filter Shelf gain/DC blocker) sit in **…**
  menus while primary controls stay visible; the matrix editor is behind **Edit routes**, the
  effects inspector opens on a rail click, and the extra modulation card uses the buttons'
  level lines. Oscillator unison is a narrow stacked `TextSlider`; the step editor draws its
  active steps and step numbers. The top bar stays fixed over an inner scroll area, menu/combo
  chrome uses the suite palette, the wave/response/envelope/LFO/scope views drop their grids,
  the ADSR drag uses stable per-frame deltas with the release handle at the sustain plateau's
  end, and the card inset/gap restore the mockup's spacing. The reference/narrow captures were
  refreshed again.
- **Actual Helm board pass (2026-12-17):** the real Helm screenshot (tytel.org) drove the
  structural rework: three 2-column groups on top (oscillators above split Sub/Mixer, feedback
  above filter with the modulation matrix, effects above extra modulation and the arpeggiator),
  three wide envelopes with 2×2 A/D/S/R clusters, LFO and step cards sharing the next row, and
  the 2/6 voice + 4/6 keyboard footer. Tests assert the Helm band order; the headless narrow
  and small-width layouts remain on the older responsive fallback.
- **Control polish (2026-12-17):** ADSR handles use grab/grabbing hands with a 22 px hit radius;
  wave, filter and LFO previews lose their filled shadows and the filter loses its cutoff guide;
  light-theme knob rings, slider rails, mixer bars and depth strips use border colours; `…`
  triggers get a 24 px hit width; and all scroll bars become solid 12 px, 2 px-radius theme
  rectangles with a 36 px minimum handle. Light-theme, menu-size, curve-only and scrollbar
  tests were added.


- **U1.7 follow-up — panel structure and info buttons (2026-12-17):** each panel's explanatory
  paragraph moved into a header **i** button (hover/accessible label) so the panel body is only
  its controls; the oscillator card is wave-left/controls-right, Sub · Mixer is
  sub-left/`LevelBar` mixer bars-right, and the LFOs are three side-by-side sub-cards. Cursor
  shapes now match the gesture. The Helm widget/panel inventory and the recorded deferrals
  (the full-window manager modal, exact Helm-window section split and copied skin) are in
  [`AUDIO-HELM-PARITY.md`](AUDIO-HELM-PARITY.md).
- **U1.6 — F1/M1 parity features (2026-12-17):** the engine formant gained four per-band
  tune/resonance/level offsets with smoothed linear scales, a pure `formant_bands`/
  `formant_response_db` pair and the XY pad plus four-band tuner and response view. The voice
  builder publishes a bounded lock-free waveform trace (every 8th sample, 128 slots) per
  voice; the page draws that trace and the selected voice's poly-LFO history. The matrix
  gained an Overlay selection that shows every route to one destination with a signed bar per
  source. MIDI gained typed RPN data entry (RPN 0 pitch-bend sensitivity and RPN 6 MPE
  Configuration), per-channel MPE zones, a separate timbre source (CC 74) and the Voice ·
  Dynamics page gained a Timbre control; the keyboard card states the zone, RPN bend range
  and hardware-capture state. The fixture limits remain explicit in AUDIO-SYNTH/AUDIO-UI:
  RPN bend range is global, zones are session state, and hardware capture is not automated.

## U1.8 — Helm widget parity and responsive density (delivered on `dev`)

**Where we are.** The page has the mockup's panel order and control vocabulary and now the
Helm widget parity work: the header **i** buttons replaced the explanatory paragraphs, the
oscillator wave/controls split, the Sub · Mixer sub-left/level-bars-right split, the three
side-by-side LFO sub-cards, the `LevelBar` mixer bars and the pointer cursors are in place.
The U1.8 rows below are delivered with their headless tests and refreshed captures; the 0.5.6
candidate on `dev` remains intentionally held without a PR or tag.

**What separated the page from Helm's own widgets and panels (closed or recorded)**

| Gap | Helm behaviour | vn-core before U1.8 | U1.8 outcome |
| --- | --- | --- | --- |
| Per-control modulation highlight | Selecting a modulation source draws a translucent highlight over destination controls | Extra modulation source selection, matrix-row highlighting and a destination overlay panel only | **Delivered:** `ModulationHighlight` paints every descriptor-bound destination with the signed route depth; the overlay remains a second view |
| Full modulation manager | Workflow for selecting a source, seeing destinations and editing depths in place | Source buttons + matrix editor + overlay | **Delivered** as a page-based manager in the matrix card (destinations, depth strips, add/remove); the full-window modal is an accepted deferral |
| Dedicated modulation slider | `ModulationSlider` strip for route depth | Route depth uses the ordinary knob | **Delivered:** compact signed `ModulationSlider`, also using the correct voice/shared depth row |
| Formant tuner | Dedicated four-band tuner board | `XyPad` + four bands of knobs + response | **Delivered:** `FormantTuner` board beside the XY pad and response; every per-band control kept |
| Text/linear sliders | Some Helm controls are text sliders or linear bars (for example unison voice counts) | Descriptor-bound knob or selector | **Delivered** for unison counts via `TextSlider`; other controls remain dials where that reads best |
| Exact Helm window sections | Actual Helm splits Sub/Mixer and Distortion/Delay/Reverb into separate sections, with its own LFO/step row | Follows the supplied mockup (combined cards, effects rail + inspector) | **Accepted deferral:** the supplied mockup layout stays |
| Visual skin | Helm's own colours, fonts, shadows and pop-up placement | vn-core theme and egui typography | **Accepted deferral:** keep the vn-core theme; match geometry, hierarchy and interaction, not copied assets |

**Responsive density and scaling (delivered)**

- The whole Synth page is checked at 100%, 125%, 150% and 200% plus narrow and tight content
  widths, with the same primary controls still painted and no text past the page edge.
- Widget margins are density-aware. The `Knob` reduces its top pad and side margins, tightens
  the label/value rows and steps the dial down when the available width is small, keeping a
  hit target of at least 24 px and the descriptor label, value and accessible metadata intact.
- Fixed columns (the 138 px oscillator controls, the mixer bars, the three LFO sub-cards and
  the instrument-bar control row) clamp their widths/gaps, keeping their mockup shape at the
  reference width and shrinking before stacking. Cards reduce padding before hiding or
  truncating a control; generic sliders no longer force a 120 px minimum.
- The same rule applies to `LevelBar`, selectors, the envelope/step editors, the XY pad and the
  keyboard: a compact mode is a tighter layout, not a different value model. Descriptor ranges,
  plans, engine semantics and accessibility metadata stay identical at every scale.
- Real-window reference/narrow captures were refreshed after the density change; the existing
  1.317 ms/frame (1360 × 4600) and 1.188 ms/frame (700 × 7600) baseline remains the comparison
  point because the render path did not change.

**Pure safe Rust constraints for U1.8**

Every widget and helper remains in `vn-ui` (control-side) with `unsafe_code = "forbid"`; no
JUCE, no C++ and no copied Helm source, skin or asset. `vn-audio` remains the pure engine and
keeps the no-allocation/no-lock/no-log render-path contract; `vn-ui` may allocate its per-frame
egui scratch but must not touch the engine, a device, the network or the filesystem. Any new
widget needs a headless gesture test, an accessible role/label where applicable and a
documented non-finite/bounds policy. The remaining work is therefore control-side and
incremental; no audio invariant needs to be loosened to achieve it.

**U1.8 exit criteria**

- The rows in the table above are either delivered or re-recorded as explicit, accepted
  deferrals in [`AUDIO-HELM-PARITY.md`](AUDIO-HELM-PARITY.md).
- The Synth page paints its primary controls at 100/125/150/200% and at the narrow width, with
  no clipped control and no lost descriptor binding.
- Tight-width captures show reduced knob/card margins before controls wrap, and existing
  gesture, keyboard, cursor and accessibility tests still pass.
- `cargo xtask ci` is green and the new screenshots are committed.

## 1. Outcome

The Synth tab should look and behave like the design reference
[`mockups/audio-helm.html`](mockups/audio-helm.html) while remaining the honest, pure-safe-Rust
vn-core instrument:

- the mockup's instrument bar, four-column grid, compact cards, effects rail, modulation
  cards, keyboard row and palette;
- every synth control the engine supports is reachable, labelled from the engine's parameter
  descriptors and visibly connected to its live value;
- every Helm behaviour that matters to a player — drag, fine drag, double-click reset,
  keyboard entry, right-click modulation actions, popovers, tooltips, source highlighting,
  live meters, selectors, envelope/step editing, XY/formant controls — has a defined and
  tested vn-core equivalent;
- the widgets are pure safe Rust, deterministic and control-side only; the audio render path
  remains allocation-, lock-, log- and block-free.

U1 is not declared complete until the mockup is checked at its reference width, at a narrow
width, with headless layout tests and with a real-window capture, and until every Helm synth
feature is either exposed or explicitly recorded as a non-goal or a later slice.

## 2. Boundaries

These boundaries are inherited from the suite and are not renegotiated by U1:

- **Helm is a behavioural reference, not a source of code or assets.** Helm's GPL source may
  be read out-of-tree to record parameter names/ranges, widget behaviour, section grouping
  and interaction rules. No Helm C++ code, JUCE look-and-feel, shader, image, font, icon, patch
  or other GPL asset enters this repository. All implementation is original Rust/egui.
- **The mockup is the visual target; the engine is the control source of truth.** A mockup
  value is illustrative. Ranges, defaults, units, choices and clamping come from the
  `ParameterDescriptor` published by `vn-audio`; destinations and routes come from the
  routing catalogue.
- **No Helm patch import and no plugin hosting.** Those remain product non-goals. Synth
  patches stay vn-core `SynthPatch` version 3 documents.
- **Helm's app-level extras are out of scope.** About/contribute/update-check, JUCE settings
  and Helm's plugin/standalone chrome are not part of the vn-core Synth page.
- **UI work does not change the audio callback.** Widgets never process audio, open a device,
  take an engine lock or run on the audio thread. Structural changes continue to prepare a
  plan off the audio thread and install it at a block boundary.
- **No `unsafe`, no new blocking I/O in the UI path.** The workspace lints stay as they are.

## 3. Reference inputs

The study inputs are fixed so the plan can be checked against them:

- the mockup HTML and PNG in [`mockups/`](mockups/);
- the current [`AUDIO-UI.md`](AUDIO-UI.md), [`AUDIO-SYNTH.md`](AUDIO-SYNTH.md),
  [`AUDIO-ROUTING.md`](AUDIO-ROUTING.md) and [`AUDIO-HELM.md`](AUDIO-HELM.md);
- the Helm source at pinned commit `abdedd527e6e1cf86636f0f1e8a3e75b06ed166a`, read
  out-of-tree for behaviour only.

The Helm source survey names these UI areas to mirror behaviourally: oscillators, sub, noise,
feedback, mixer, filter, amplitude/filter/modulation envelopes, two mono LFOs and one poly LFO,
step sequencer, modulation manager and extra modulation, arpeggiator, voice/dynamics, volume,
delay, reverb, distortion, formant (including the XY pad and four-band tuner), stutter, BPM,
patch selector/browser/save/delete, MIDI keyboard and global tooltip. Its component inventory
is the reference for the widget contracts in section 6.

## 4. Current vn-core inventory

Already present in `vn-ui::audio` (pure views, feature-gated behind `audio`):

- `Knob`, `WaveView`, `FilterResponseView`, `EnvelopeView`, `EnvelopeEditor`, `LfoView`,
  `ScopeView`, `StepSequencerView`, `StepSequencerEditor`, `ModMatrixView`,
  `ModMeterView`, `VoiceMeter` and `KeyboardView`.

Already present in the reference application's Synth tab:

- patch strip and bank, master row, oscillator/sub/feedback controls, three envelope editors,
  filter type/form/cutoff/Q/drive/keytrack/blend/shelf/envelope-depth, effects card, LFO
  card, route editor/matrix, step editor, arpeggiator, voice analysis, voice dynamics,
  keyboard/Hold/MIDI, and the engine descriptor helpers used by those cards.

Already present in the engine and routing work:

- route catalogue and validation, shared matrix/targets, effect modulation inputs, the
  amplitude-envelope source with control-level readback, the lock-free modulation readback,
  the bounded output tap, deterministic waveform/filter preview helpers, and the
  allocation-free render guards.

Gaps this plan closes:

- The page is organised as three-engine-style cards, not the mockup's instrument bar and
  four-column composition.
- Selectors, tooltips, right-click parameter menus, keyboard text entry, modulation rings
  and a reusable parameter-binding layer are app-local or absent.
- The compact effects rail does not yet expose an inspector for all five effect nodes.
- The modulation manager interaction (source buttons, live meters, destination highlighting
  and per-destination editing) is not yet presented in the Helm/mockup form.
- F1/M1 engine features needed for the full Helm surface (formant tuner/XY pad, per-voice
  traces, destination overlays, MPE timbre/RPN rows) were not implemented before U1.6; the
  engine slices and the page rows are now delivered, with the remaining limits recorded in
  `AUDIO-SYNTH.md` and `AUDIO-UI.md`.
- The `vn-ui-test` harness draws frames but has no input-event helper for verifying drag,
  double-click, wheel, right-click and keyboard gestures headlessly.

## 5. Helm feature parity matrix

The matrix is the scope contract. A row marked **gate** must be satisfied before U1 can be
called complete; a row marked **non-goal** is deliberately outside the synth page.

| Area | Helm reference to match | Current vn-core | U1 phase | Parity requirement |
| --- | --- | --- | --- | --- |
| Instrument bar | Patch mark/name/meta, browse and save, output scope, volume, BPM, voices, arp switch | Patch card and master row in separate places | U1.2 | Gate: bar exists in the mockup arrangement; scope and live voice count work |
| Oscillators 1/2 | Waveform selector/viewer, transpose, tune, unison, detune, spread, harmonize, level, cross-mod | Engine controls and waveform preview exist; layout differs | U1.3 | Gate: every oscillator parameter is reachable and descriptor-bound |
| Sub / mixer / noise | Sub waveform, octave, shuffle, level; noise level; mixer levels | Engine controls exist | U1.3 | Gate: all controls visible and live |
| Feedback | Feedback amount/transpose/tune | Engine controls exist | U1.3 | Gate: all controls visible and live |
| Filter | Type/style/form, cutoff, Q, drive, keytrack, blend, shelf, envelope depth, response curve | Engine + response view exist; layout differs | U1.3 | Gate: response view follows the same values as the engine |
| Envelopes | Amplitude/filter/mod envelope graphs with delay, hold, curve and ADSR | Three envelope editors exist | U1.3 | Gate: drag and knob edits stay in sync; all parameters reachable |
| LFOs | Two mono + one poly LFO: waveform, rate, depth, phase, sync/retrigger | Engine + view exist; card layout differs | U1.3 | Gate: three LFO cards and their sync/retrigger choices |
| Step sequencer | Up to 32 steps, active count, tempo/division, smoothing, retrigger | Editor/view exist; mockup shows 16 bars | U1.3 | Gate: all 32 engine steps are reachable without hiding functionality (paged or compact display is fine) |
| Arpeggiator | On/off, pattern, octaves, gate, sync, retrigger | Engine/control-side arp exists | U1.2/3 | Gate: controls match the mockup top bar and are complete |
| Modulation matrix | Source/destination/depth editor, row highlight, signed depth, full-scale label | Functional route editor exists | U1.4 | Gate: fixed plan semantics remain; live depth; invalid edits show the engine refusal |
| Modulation manager / extra modulation | Source buttons, live meters, destination highlighting/overlays, per-destination edit | Source chips/meters exist inside matrix; destination overlays absent | U1.4 + F1 | Gate for buttons/meters; destination overlays after F1 |
| Effects rail | Five compact nodes with switches, full parameters available | Full effects card exists | U1.5 | Gate: rail matches mockup and every effect parameter is reachable through an inspector |
| Formant tuner / XY pad | Four-band tuner with response and XY pad | Engine has Formant X/Y only | F1 | Gate for full Helm parity; engine slice first |
| Voice dynamics | Polyphony, mode (poly/mono/legato), portamento, velocity track, velocity, aftertouch, mod wheel, pitch bend, bend range, sustain, panic | Controls exist | U1.3 | Gate: all controls reachable; state matches engine |
| MPE / MIDI | MIDI/MPE input and expression controls | MIDI/MPE byte path exists; MPE zone/timbre and RPN missing | M1 | Gate for full Helm parity of expression; M1 engine slice first |
| Keyboard | Four-octave C3–B6 keyboard, Hold, MIDI/MPE input, live note scheduling | Playable keyboard + Hold + MIDI card exist | U1.3 | Gate: interaction and focus behave like the mockup |
| Patch browser | Browse, load, save, delete/search behaviour from Helm | Factory + local bank, load/save by name; no search/delete UI | U1.5 | Gate: browse and save; search/delete are parity extras agreed in U1.5 |
| Per-voice traces | No Helm equivalent in the mockup; current page has an envelope trace | Envelope history exists; per-voice waveform/LFO traces absent | F1 | Decision: keep the envelope trace as a collapsible strip; add waveforms/LFO traces only with F1 |
| Helm app extras | About, contribute, update check, plugin wrapper, settings | Not part of the vn-core page | non-goal | Do not add |

## 6. Widget contracts

Every widget below must satisfy the same reliability rules:

- It owns no audio state and no engine handle. The caller owns the value; the widget returns
  whether it changed, or a typed `ControlChange`.
- Ranges, defaults, units, choice lists, formatting and clamping come from
  `ParameterDescriptor` (via a new parameter-binding view), never from duplicated literals.
- It is deterministic: the same value, viewport and input produce the same shapes/text.
  No timer-driven animation is part of the widget; live meters are explicit callers.
- It tolerates non-finite and out-of-range input by clamping to a documented safe value
  without panicking or poisoning its state.
- It paints within its allocated rectangle, clips correctly and reports its accessible
  role, name and value through egui's `widget_info`.
- It supports keyboard focus and arrow adjustment where the control is numeric, and has a
  documented focus order in the Synth page.
- It allocates no unbounded state per frame. Labels are borrowed where possible; value text
  formatting is bounded; any history is a fixed-size ring owned by the caller.

### 6.1 Existing widgets to harden

| Widget | Current state | Contract to finish | Tests |
| --- | --- | --- | --- |
| `Knob` | Drag, Shift fine, double-click default, arrow keys, descriptor formatting via the app helper | Hover tooltip with label/value/unit; right-click menu (default, copy value, clear modulations, list destination routes); explicit keyboard entry; visible focus; bipolar and logarithmic mapping; disabled state; modulation ring overlay entry point | mapping/round-trip, non-finite/clamp, drag capture outside bounds, Shift fine, double-click, keyboard, right-click, tooltip |
| `WaveView` | Pure waveform preview from vn-audio preview helpers, Signal/Osc/Samples variants | Selector variant with popup and keyboard; selection label; no hidden generator | each oscillator waveform previews without panic; selection round-trip |
| `FilterResponseView` | Drawn from filter response helpers | All response types/forms/blend/shelf choices; accessible summary | response matches `filter_response_db` at fixed points; every type draws |
| `EnvelopeView` / `EnvelopeEditor` | Draggable ADSR, delay/hold/curve | Pointer capture, keyboard/value entry, reset, disabled state, focus ring, sync between graph and knobs | drag outside, reset, graph↔value consistency, non-finite values |
| `LfoView` | Waveform preview | Waveform selector, rate/depth/phase/sync/retrigger controls, accessible labels | waveform set, sync/retrigger choices, rate bounds |
| `ScopeView` | Bounded sample view | Buffer-length change without allocation surprises, no-data state, clip indicator | empty/full ring, resize, non-finite samples |
| `StepSequencerView` / `StepSequencerEditor` | 32-step editing | 32-step reachability in the mockup's width, active count, drag paint, reset/clear, keyboard | click/drag, active count, bounds, 32-step access |
| `ModMatrixView` / `ModMeterView` | Route rows and source meters | Mockup table presentation, signed depth bars, source highlight, hover/selected state, add/remove, per-row validation | add/remove, duplicate/cycle refusal text, depth edit live, source highlight, meter update |
| `VoiceMeter` | Peak/hold/clip display | Honest hold/clip semantics, no-data state, accessible text | decay/latch/no-data |
| `KeyboardView` | Playable C3–B6 with Hold | Keyboard focus, velocity/aftertouch/mod-wheel behavior, pointer capture, note-off on focus loss, accessibility | press/drag/release, hold latch, focus loss, bounds |

### 6.2 Widgets to add

| Widget | Purpose | Contract | Tests |
| --- | --- | --- | --- |
| Unified parameter selector | Waveform, filter type/style/form, sync division, arp pattern, LFO waveform | Popup/menu, keyboard navigation, label from descriptor, value round-trip | open/select/cancel, keyboard, out-of-range choice ignored |
| Tooltip / hover card | Helm-style parameter hint and value readout | Appears on hover/focus; contains label, formatted value, unit and destination routes; does not intercept clicks | text content, hide on leave, accessible name |
| Right-click parameter menu | Default reset, copy value, clear modulation, open matrix row | Bounded menu; actions return typed changes; no direct engine access | each action, cancellation |
| Modulation ring / overlay | Show modulation depth/amount on a destination control | Borrows route state; no mutation; updates when routes change | zero/one/many routes, selection highlight |
| XY pad | Two-axis control for Formant X/Y (F1) | Pointer/keys, clamped axes, visual crosshair, accessible values | corners, drag, non-finite |
| Formant response view | Four-band vowel response (F1) | Reads four band parameters; no audio rate work | fixed points per band |
| Patch browser panel | Factory/local bank, search, load, save, delete | Bounded list, no disk I/O on the UI thread (host action), error notice | search/filter, shadowing, save/delete round-trip through the host test |
| Effect inspector | Full parameters of the selected effect node | Opens from the compact rail; closes without losing edits; every parameter descriptor-backed | open each node, edit, close, disabled node |
| Master / top-bar scope | Bounded output scope like the mockup | Reuses bounded tap/readback; no engine calls from paint | no-data, live update, clipping |

### 6.3 Parameter binding layer

A small view layer (in `vn-ui::audio` or an adjacent module) should bind a widget to a
`ParameterDescriptor` plus a value:

- one place converts descriptor bounds/default/scale/precision/choices to widget options;
- one place formats the value text (including the selected choice label);
- one place clamps and rejects non-finite input;
- one place defines how the value maps to the engine event (the app still owns the actual
  event send, so the UI never touches an audio handle).

This removes the current duplicate range/format logic in the application and makes a missing
descriptor a compile-time or focused-test failure rather than a silent dead control.

## 7. Architecture and data flow

The reliability property is a one-way control flow:

```text
widget (value + descriptor)
    -> SynthUi model / pending control changes
    -> app control message or parameter target (worker thread)
    -> engine plan / scheduled event at a block boundary
    -> audio callback (allocation-free, lock-free, no logging, no blocking)
    -> lock-free readback / bounded output tap
    -> UI frame (bounded drains, once per frame)
```

- **Single source of truth:** patch controls live in the `SynthUi` model; the engine's
  descriptors define ranges/defaults. No widget stores a second copy of a range or unit.
- **Latest-value semantics:** continuous controls send bounded latest-value parameter
  updates; they never queue one message per pixel when the control has not changed.
- **Structural edits:** route add/remove/retarget and graph changes prepare a new plan off
  the audio thread and install it at a block boundary. The page says when a running graph was
  cut and releases its sounding notes, as it does today.
- **No audio-thread work from widgets:** no locks, no disk, no logging, no plan building, no
  thread spawns, no engine calls from a widget draw. Readback and meters are lock-free atomics
  or bounded copies drained on the control side.
- **Readback cadence:** voice meters, modulation meters, scope and traces update on the UI
  frame cadence; they never ask the audio thread to wait for a frame.
- **State separation:** selection/focus/expanded-card state is ephemeral UI state and is not
  part of a patch; patch values and routes are the serializable state.
- **Error handling:** an invalid value is refused or clamped with a visible notice; a plan
  build error keeps the previous routes and displays the engine's typed message.

## 8. Reliability programme

### 8.1 Deterministic widget tests

- Unit-test every numeric mapping: descriptor min/max/default, midpoint, logarithmic range,
  zero-width range, non-finite input, out-of-range input, precision and displayed text.
- Test gesture state machines as pure state: drag start/move/end, pointer leaving the
  rectangle, Shift fine, wheel step, double-click reset, right-click menu actions, Escape
  cancel, keyboard focus and arrows. Extend `vn-ui-test` with a `RawInput` event helper so
  these run headlessly without a GPU.
- Test widget geometry/paint determinism: two draws of the same state produce the same text
  and mesh count; draw at 100%, 125%, 150% and 200% scale; minimum hit targets and no
  painted text outside its clip.
- Test accessibility metadata: every interactive widget has a name, role and current value;
  every control is reachable by keyboard in a documented order; contrast checks use the
  existing theme tests.
- Test the parameter-binding layer against the engine descriptor list: every used
  descriptor has an option/format path; every visible parameter has a descriptor; no
  duplicate ranges/defaults in application code.

### 8.2 Integration and audio invariants

- Keep `cargo xtask ci` green at every phase and keep the allocation guard, layer audit and
  unsafe audit unchanged.
- Add a model-to-engine contract test: edit a patch through the same value model the widgets
  use, then install/render it and compare against loading the serialized `SynthPatch`
  directly. A widget edit and a patch round-trip must produce the same engine values.
- Keep route validation tested in both directions: UI filters impossible combinations, and
  the builder is the final authority for capacity, duplicate, cycle and availability errors.
- Test the control path's failure cases: closed stream, device change, plan-build refusal,
  dropped event, dropped tap frame. The UI shows the count or notice; it does not pretend the
  operation succeeded.
- No widget may introduce an audio-thread operation. The existing `assert_no_alloc` and layer
  audits are the gate; a UI phase that would need an audio change must pause and add a
  dedicated engine slice first.

### 8.3 Visual verification

- Headless render assertions at the mockup's reference width (1360 px), a laptop width and a
  narrow width: all mockup card headings and primary controls are painted and visible, no
  card overlap, no text clipped, the keyboard row stays usable.
- Real-window capture of the Synth tab at the reference width and at a narrow width, stored
  under `docs/screenshots/` and compared with
  [`mockups/audio-helm.png`](mockups/audio-helm.png). The capture is the evidence; the
  headless tests are the repeatable guard.
- DPI check at 100%, 125% and 150% on Windows, plus the platform build check required by
  `AGENTS.md`.
- If the exact mockup conflicts with an engine truth, the engine and the descriptor win and
  the difference is recorded in [`AUDIO-UI.md`](AUDIO-UI.md), not hidden with a fake value.

### 8.4 Performance and resource discipline

- Measure a headless Synth-tab draw loop at the mockup width and at the narrow width. Record
  draw time and allocation behaviour in the phase notes; a regression that turns constant
  work into per-frame history growth is a defect.
- Keep all live histories bounded (scope ring, envelope history, peak hold, readback tables).
- No unbounded collections in widget state; lists (patch browser, routes, effects) are
  bounded by engine limits or the bank size and are rebuilt from state, not cached forever.
- The audio benchmark rows remain the reference for the render path; the workspace bench
  stays free of UI code.

### 8.5 Review and documentation gates per phase

Each phase keeps the gate green, adds tests, updates the affected docs and records current
limits rather than implied parity. A phase is not merged until:

1. its widget contracts and tests are present;
2. the Synth page's headless tests pass at reference and narrow widths;
3. the audio invariants and audits still pass;
4. any new visual detail is reflected in [`AUDIO-UI.md`](AUDIO-UI.md) and, where it changes
   the design, in the mockup delta list;
5. the next phase's dependencies are explicit (F1/M1 are not faked).

## 9. Delivery phases

Rough sizing is relative, not a schedule promise. Each phase is one or more commits on `dev`
with the gate green. The 0.5.6 release candidate is held on `dev` without a PR or tag; U1.8 is
delivered on `dev` with the remaining rows explicitly deferred in
[`AUDIO-HELM-PARITY.md`](AUDIO-HELM-PARITY.md).

| Phase | Work | Exit criteria |
| --- | --- | --- |
| **U1.0 Reference contract** | Freeze this plan; record the Helm behaviour inventory and the 6.1–6.2 widget contracts; decide the page-chrome and Voice · Analysis placement; confirm which mockup cards are in the first visual pass | This plan; a signed-off parity matrix; no engine uncertainty left in the first pass |
| **U1.1 Widget foundation** | Parameter-binding layer; harden the existing 12 audio views; add selector, tooltip, right-click menu, focus/accessibility and input-event helpers in `vn-ui-test`; property/gesture tests | All widget contracts in 6.1 pass; no page layout change yet; gate green |
| **U1.2 Shell and top bar** | Instrument bar, patch mark/name/actions, output scope, volume/BPM/voices/arp; responsive four-column grid; page-chrome decision; card/rail primitives | Synth page draws the mockup shell at reference and narrow widths; existing controls still reachable |
| **U1.3 Instrument cards** | Oscillators, sub/mixer, noise, feedback, filter + response, three envelopes, LFOs, 32-step sequencer, effects rail with inspector, voice dynamics, keyboard row | Every engine control in those areas is reachable and descriptor-bound; headless and real-window capture pass |
| **U1.4 Modulation interaction** | Extra modulation card, source buttons/live meters, matrix presentation, row highlight, per-destination modulation menu, additive add/remove flow, selected-source state | Route editing matches the mockup; invalid routes show the engine message; no plan/audio invariant regressed |
| **U1.5 Effects and patch workflow** | Full effect inspector for all five nodes; patch browser search/delete/save/save-as; factory/local shadowing; error notices | Every effect parameter reachable; patch workflow round-trips through host tests; no UI disk I/O |
| **U1.6 F1/M1 parity features** | Formant four-band tuner + XY pad + response; per-voice waveform/LFO traces; destination overlays; MPE zone/timbre and RPN bend-range rows, hardware capture row | Feature matrix rows marked F1/M1 are exposed and tested; no mockup control is faked |
| **U1.7 Hardening and release** | Cross-width/DPI/accessibility pass; screenshot comparison; performance notes; docs, changelog, version and release; final mockup delta record | Acceptance checklist below passes; release tagged from `main` |
| **U1.8 Helm widget parity and density** | Per-control modulation highlight/manager; dedicated modulation slider and formant tuner; linear/text-slider choices; density-aware knobs and fixed columns; 100/125/150/200% and narrow captures; parity inventory closure | **Delivered on `dev`:** U1.8 exit criteria met; gate green; remaining rows explicitly deferred in `AUDIO-HELM-PARITY.md` |

If the product decision is to ship the visual pass before F1/M1, U1.3–U1.5 may be released as
an intermediate version with the F1/M1 rows explicitly still open. They must not be reported
as Helm parity until U1.6 is complete.

## 10. Acceptance checklist

- [x] Synth tab matches the mockup's instrument bar, four-column composition, card order,
      effects rail, modulation cards and keyboard row at the reference width.
- [x] All 32-voice, routing, effects, envelope, LFO, step, arp, keyboard and MIDI controls
      that the engine exposes are reachable; no dead control remains.
- [x] Every visible numeric/choice control uses an engine `ParameterDescriptor`; no
      duplicated range/default/unit/format literal remains in the page.
- [x] F1/M1 rows in the parity matrix are complete, or explicitly recorded as deferred in
      `AUDIO-UI.md` and the release notes.
- [x] `Knob`, envelope, step, matrix, filter response, scope, keyboard and the new widgets
      pass gesture, keyboard, accessibility, non-finite, DPI and geometry tests.
- [x] `vn-ui-test` has an input-event path and the new interaction tests use it.
- [x] Headless draw at reference, tight and narrow widths passes; the refreshed real-window
      captures are stored and compared with the mockup.
- [x] `cargo xtask ci` is green; audio allocation/layer/unsafe audits unchanged.
- [x] `AUDIO-UI.md`, `AUDIO-ROUTING.md` and the mockup delta list reflect the delivered
      behaviour and its remaining limits.
- [x] No Helm code, asset, font, icon, preset or GPL source is present in the repository or
      the release archive.
- [ ] The 0.5.6 release is tagged from `main` only, with the tag on the merged commit, after
      the visual pass is accepted.

## 11. Risks and open decisions

- **Scope creep from "all Helm features".** The parity matrix is the line. Helm's app shell,
  preset ecosystem and plugin hosting stay outside; F1/M1 are explicit engine slices, not UI
  shortcuts.
- **Pixel parity across fonts and platforms.** The mockup is a 1360 px design; egui text
  metrics differ by platform/DPI. The test strategy uses geometry plus text visibility plus
  a real-window comparison, not a brittle pixel assertion.
- **Four columns at narrow widths.** The mockup has no narrow layout. The page must collapse
  in a documented order (cards stack, effects rail stays usable, keyboard remains playable)
  without hiding controls.
- **Modulation management is both a UI and a plan problem.** Live depth stays a parameter;
  structural edits rebuild a plan and may cut sounding notes. The UI must keep that
  distinction explicit in copy and notices.
- **F1/M1 dependencies.** A destination overlay or MPE row must wait for the engine contract;
  adding a control without an engine path would break the "engine is the source of truth"
  rule.
- **Visual assets and licensing.** The mockup's own palette/typography comes from the
  repository's design system; no Helm skin, icon, font or shader is used.
- **Reliability cost of richness.** A dense page should not become a source of frame-time
  regressions; bounded state, borrowed labels, fixed-size histories and measured draw loops
  are part of every phase's exit criteria.

## 12. Open decisions to confirm before U1.2

These are the few decisions that change layout or scope; the recommendation is the default
for implementation:

1. **Page chrome:** the Audio page now offers **one tab, the Synth instrument** (updated
   decision). The older Signal & mixer and Analysis views remain in the code and their tests
   for a later tab; the host header and the shell frame stay outside the mockup's panel.
2. **Voice · Analysis:** keep the envelope history as a collapsible strip below the grid;
   add per-voice waveform/LFO traces only alongside F1. (Recommended: the mockup has no such
   card, but the analysis history is useful evidence.)
3. **Step count display:** expose all 32 engine steps in the mockup's step card, with a paged
   or compact 32-bar presentation; do not cap the engine at the mockup's illustrative 16.
   (Recommended: compact 32 bars with the active count visible.)
4. **Effects rail:** the rail toggles the five nodes; selecting a node opens an inspector
   with every parameter. (Recommended: keeps the mockup slim without hiding features.)
5. **Patch browser extras:** include search and delete only if the host patch bank can
   round-trip them without UI disk I/O; otherwise phase U1.5 lists them as a later bank
   slice. (Recommended: implement through host actions, not direct UI file I/O.)
