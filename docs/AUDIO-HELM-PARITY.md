# Helm widget and panel parity

**Status: living inventory (2026-12-17).** The Audio page follows the supplied
`docs/mockups/audio-helm.png` layout and the Helm widget vocabulary, implemented in safe Rust in
`vn-ui` and `vn-core-demo`. This page records what is already done and what is still missing so a
later pass can continue without re-discovering it. It is an implementation inventory, not a
measurement record; the measured engine comparisons live in [`AUDIO-HELM.md`](AUDIO-HELM.md).

Reference source inspected for behaviour (not copied): `mtytel/helm` commit
`abdedd527e6e1cf86636f0f1e8a3e75b06ed166a`, `src/editor_components/` and
`src/editor_sections/`. No Helm source, skin, patch or other GPL asset is committed.

## 1. Panels

The Synth page's four-column grid now has the mockup's panel order. Every panel has a compact
header (title, metadata, and an **i** circle that shows the panel explanation on hover) and no
explanatory paragraph under its controls.

| Panel | vn-core location | Structure | Status |
| --- | --- | --- | --- |
| Oscillators | column 1 | wave left, controls right (1fr / 138 px), two oscillators | done |
| Sub · Mixer | column 1 | sub controls left, four vertical mixer level bars right | done |
| Amplitude envelope | column 1 | ADSR graph + knobs | done |
| Feedback | column 2 | three knobs | done |
| Filter | column 2 | response graph + selectors + knobs | done |
| Filter envelope | column 2 | ADSR graph + knobs | done |
| Modulation envelope | column 2 | ADSR graph + knobs | done |
| LFOs | column 3 | three side-by-side sub-cards (two mono + one poly) | done |
| Step sequencer | column 3 | editable 32-step graph + sync/smoothing | done |
| Modulation matrix | column 3 | live table + editable route list | done |
| Extra modulation | column 4 | three-column source buttons + meters + destination overlay | done |
| Effects | column 4 | five-node rail + inspector (distortion, delay, reverb, formant, stutter) | done |
| Voice · Dynamics | bottom row | policy, portamento, voice/expression knobs | done |
| Keyboard | bottom row | four-octave keyboard, hold, MIDI/MPE rows | done |
| Arpeggiator | below the keyboard row | live pattern/octave/gate controls (not in the mockup, kept for the engine's full arp) | extra |
| Voice · Analysis | collapsible strip below the arp | per-voice envelope, LFO and waveform traces (not in the mockup) | extra |

**Known structural difference from the full Helm application:** Helm's own window splits some
sections that the mockup combines (for example separate Sub and Mixer sections, separate
Distortion/Delay/Reverb sections, and its own LFO/step row). This page follows the supplied
mockup. If exact Helm-window section splitting is required, it is a further layout change, not a
missing engine control.

## 2. Widgets

| Helm component / relation | vn-core equivalent | Status |
| --- | --- | --- |
| `SynthSlider` rotary (RotaryHorizontalVerticalDrag) | `vn_ui::audio::Knob` | done: 30 px accent and 25 px small variants, amber ring variant, vertical-drag, Shift fine, arrows, double-click default, right-click reset |
| `SynthSlider` linear horizontal | `ParameterSlider`, `widgets::slider*` | done |
| `SynthSlider` linear bar vertical | `vn_ui::audio::LevelBar` | done and used by the mixer (click/drag, keyboard, tooltip, accessible slider) |
| `SynthButton` | `ParameterSwitch`, `widgets::switch` | done |
| `TextSlider` / `TextSelector` / `WaveSelector` | `ParameterSelector`, `Knob`, compact dropdowns | done; some Helm text sliders are represented as knobs |
| `TempoSelector`, `RetriggerSelector`, `FilterSelector` | compact dropdowns driven by engine descriptors | done |
| `XyPad` | `XyPad` | done (formant; clamps, keyboard steps, inverted Y) |
| `GraphicalEnvelope` | `EnvelopeEditor` + `EnvelopeView` | done (four draggable handles, per-handle resize cursors) |
| `GraphicalStepSequencer` | `StepSequencerEditor` + `StepSequencerView` | done (signed steps, drag, playhead, vertical resize cursor) |
| `WaveViewer` | `WaveView` | done (waveform, LFO, trace, fill) |
| `FilterResponse` | `FilterResponseView` | done |
| `FormantResponse` | `FormantResponseView` | done (response curve + band markers) |
| `Oscilloscope` | `ScopeView` | done |
| `MidiKeyboard` | `KeyboardView` | done (four octaves, click/drag, hold, light/dark keys) |
| `ModulationMeter` | `ModMeterView` | done |
| `ModulationButton` | `ModSourceButton` | done |
| `PatchSelector` / `PatchBrowser` | patch bar + browser in `vn-core-demo` | done |
| `FormantTuner` | `XyPad` + per-band knobs + response | partial: the Helm-style dedicated tuner board is not reproduced one-to-one |
| `ModulationSlider` | route depth knobs; `ParameterSlider` available | partial: no dedicated per-route miniature slider strip |
| `ModulationHighlight` | destination overlay panel | **missing**: selecting a source does not draw Helm's translucent per-control highlight ellipse over every destination control |
| `GlobalToolTip` | egui hover tooltips | done; panel explanations use the new **i** button |
| `BpmSection` / `VolumeSection` | top-bar knobs | done |
| `ArpSection` | Arpeggiator card | done (more accessible than the mockup's top-bar-only ARP switch) |
| `FullInterface` modulation manager | Extra modulation + matrix + destination overlay | partial: the workflow is panel-based, not Helm's full-window modulation manager |

## 3. Engine deltas already recorded

These are behavioural differences, not missing controls; the measured numbers are in
[`AUDIO-HELM.md`](AUDIO-HELM.md).

- Unison normalisation differs (Helm reaches its hard clamp in the fixture; vn-core applies
  `1/unison`).
- The 24 dB filter roll-off diverges above the cutoff; pass-band through H3 is close.
- Envelope decay/release laws differ (Helm exponential, vn-core deliberately linear).
- Reverb input gain and formant absolute gain differ; the formant vowel family is close.
- Stutter roughness is close but not identical.
- Helm's arpeggiator is control-side in vn-core and is covered by its own tests, not the
  engine-fixture set.

## 4. Work completed in the 0.5.6 widget/panel pass

- Panel explanation paragraphs moved into header **i** buttons; the body no longer carries the
  long explanatory copy. Dynamic status lines (voice count, route count, BPM-derived division,
  connected device) remain.
- Oscillator card restructured to wave-left/controls-right; Sub · Mixer card to sub-left/bars-right;
  LFO card to three side-by-side sub-cards.
- `LevelBar` added to `vn-ui::audio` and used for the mixer levels.
- Mouse cursors revised: knobs and sliders use resize cursors, envelope handles show
  horizontal/vertical resize depending on the handle, step bars show vertical resize, XY pads
  show crosshair while hovering and grabbing while dragging.
- All existing controls and descriptor bindings are retained; the info button is exposed as an
  accessible button with the full explanation as its label.

## 5. What remains

1. **Per-control modulation highlight** (Helm's `ModulationHighlight`) and a full modulation
   manager workflow. The current equivalent is the Extra modulation source highlight plus the
   Modulation matrix rows and destination overlay.
2. **Dedicated modulation slider strip** for route depths; current depths use knobs.
3. **One-to-one Helm look** for text sliders, patch/save chrome and the formant tuner; behaviour
   is present but the layout is not identical.
4. **Exact Helm-window panel split** as described in section 1, if that is preferred over the
   supplied mockup.
5. Engine-law deltas listed in section 3 (deliberate records, not UI defects).

## 6. Where this sits in the development plan

- **2026-12-17:** U1.1a–U1.7 are delivered on `dev`; the 0.5.6 release candidate is held on
  `dev` without a PR or tag at the user's request. The mockup panel structure, info buttons,
  `LevelBar` and pointer cursors are in the tree.
- **Next:** U1.8 — Helm widget parity and responsive density, planned in
  [`AUDIO-UI-PLAN.md`](AUDIO-UI-PLAN.md). It covers the items in section 5 and the scaling work
  in section 7. It is not started, and this document must not mark those items done until their
  tests and captures exist.
- The engine's measured Helm deltas (section 3) are a separate record: they are not waiting on
  this UI slice.

## 7. Scaling and tight-width plan (U1.8)

- **Scale before hiding.** The Synth page runs at 100/125/150% today; the real-window capture
  uses the host's 150%. U1.8 adds a 200% headless check and a tight-width geometry assertion.
  Controls must stay readable and reachable; a card tightens its own padding and gaps before it
  wraps or stacks.
- **Knob margins.** The current `Knob` reserves an 8 px top pad and a 46 px label/value depth
  and allocates at least 60 px of width regardless of available space. Under U1.8 the knob will
  take less margin when the card is tight — smaller top/side padding, tighter label/value rows,
  then a smaller dial if needed — before deciding to wrap. The hit target stays at least 24 px,
  the dial remains legible, and the descriptor label, value and accessible metadata stay intact.
  The compact projection is a layout choice, not a new parameter model.
- **Fixed columns.** The 138 px oscillator controls column, the four mixer bars and the three
  LFO sub-cards should clamp their widths at narrow content widths: preserve the mockup shape at
  the reference width and shrink gaps/margins before stacking. The same rule applies to
  `LevelBar`, selectors, envelope/step editors, the XY pad and the keyboard.
- **Tests and captures.** Every scale and width keeps the headless gesture, keyboard, cursor
  and accessibility tests green; a new screenshot pair records the tight layout before it is
  called finished. The existing draw-time baseline (1.317 ms/frame at 1360 × 4600 and
  1.188 ms/frame at 700 × 7600) remains the comparison point.

## 8. Pure safe Rust scope for the remaining work

All of the missing widgets and density work are control-side `vn-ui`/`vn-core-demo` changes.
`unsafe_code = "forbid"` stays; no JUCE, C++, Helm source, skin, font or other GPL asset is
introduced. `vn-ui` paints with egui and does not touch the engine, device, network or
filesystem. The engine's `vn-audio` render path keeps its no-allocation/no-lock/no-log contract;
the modulation highlight and manager, if delivered, remain UI projections over the existing
engine route model rather than new audio-path behaviour. Each new widget needs a pure-Rust
implementation, a headless interaction test, an accessible role/label where applicable and a
documented non-finite/bounds policy before it is called part of the port.
