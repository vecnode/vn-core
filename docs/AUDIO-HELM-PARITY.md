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

The Synth page's Helm six-column board now has Helm's panel order and band grouping. Every panel
has a compact header (title, metadata, and an **i** circle that shows the panel explanation on
hover) and no explanatory paragraph under its controls. The Audio screen is its own surface: no
shell page heading and no one-tab strip, with one compact status/device bar above the instrument
bar; the host rail and application top bar remain.

| Panel | vn-core location | Structure | Status |
| --- | --- | --- | --- |
| Oscillators | top-left 2-column group | wave left, controls right (1fr / 138 px), two oscillators | done |
| Sub / Mixer | below Oscillators, split into two 1-column cards | sub controls left; four vertical mixer level bars right | done |
| Amplitude envelope | envelope band, left | wide ADSR graph + 2x2 knobs + secondary menu | done |
| Feedback | top-middle 2-column group | three knobs | done |
| Filter | top-middle group, below Feedback | response graph + knobs + selectors + secondary menu | done |
| Filter envelope | envelope band, middle | wide ADSR graph + 2x2 knobs + secondary menu | done |
| Modulation envelope | envelope band, right | wide ADSR graph + 2x2 knobs + secondary menu | done |
| LFOs | LFO band, left half | three side-by-side sub-cards (two mono + one poly), primary rate/depth + menu | done |
| Step sequencer | LFO band, right half | active-step graph with numbers + primary knobs + menu | done |
| Modulation matrix | top-middle group, below Filter | live table + manager (selected source) or Edit routes editor | done |
| Extra modulation | top-right 2-column group, below Effects | three-column source buttons with level lines + destination overlay | done |
| Effects | top-right 2-column group | five-node rail + click-to-open inspector (distortion, delay, reverb, formant, stutter) | done |
| Voice · Dynamics | footer, 2/6 width | policy, portamento, voice/expression knobs | done |
| Keyboard | footer, 4/6 width | four-octave keyboard, hold, MIDI/MPE rows | done |
| Arpeggiator | top-right group, below Extra modulation | live pattern/octave/gate controls (not in Helm's module set, kept for the engine's full arp) | extra |
| Voice · Analysis | collapsible strip below the board | per-voice envelope, LFO and waveform traces (not in Helm) | extra |

**Known structural difference from the full Helm application:** Helm has five separate effect
cards in its right-hand area, while this page keeps the five-node effects rail and one
click-to-open inspector; the extra modulation card, modulation matrix and arpeggiator fill the
shorter groups so the six-column bands align. The title bars also keep their metadata and info
controls instead of Helm's plain centered titles. These are deliberate vn-core workflow and
accessibility choices; no control is missing.

## 2. Widgets

| Helm component / relation | vn-core equivalent | Status |
| --- | --- | --- |
| `SynthSlider` rotary (RotaryHorizontalVerticalDrag) | `vn_ui::audio::Knob` | done: 30 px accent and 25 px small variants, amber ring variant, vertical-drag, Shift fine, arrows, double-click default, right-click reset |
| `SynthSlider` linear horizontal | `ParameterSlider`, `widgets::slider*` | done |
| `SynthSlider` linear bar vertical | `vn_ui::audio::LevelBar` | done and used by the mixer (click/drag, keyboard, tooltip, accessible slider) |
| `SynthButton` | `ParameterSwitch`, `widgets::switch` | done |
| `TextSlider` / `TextSelector` / `WaveSelector` | `TextSlider`, `ParameterSelector`, `Knob`, compact dropdowns | done: the unison voice counts use the new compact descriptor-bound `TextSlider`; other numeric controls use the dial or linear slider where that reads best |
| `TempoSelector`, `RetriggerSelector`, `FilterSelector` | compact dropdowns driven by engine descriptors | done |
| `XyPad` | `XyPad` | done (formant; clamps, keyboard steps, inverted Y) |
| `GraphicalEnvelope` | `EnvelopeEditor` + `EnvelopeView` | done (four draggable handles, grab/grabbing hand cursor) |
| `GraphicalStepSequencer` | `StepSequencerEditor` + `StepSequencerView` | done (signed steps, drag, playhead, vertical resize cursor) |
| `WaveViewer` | `WaveView` | done (waveform, LFO and trace outlines; no filled shadow) |
| `FilterResponse` | `FilterResponseView` | done |
| `FormantResponse` | `FormantResponseView` | done (response curve + band markers) |
| `Oscilloscope` | `ScopeView` | done |
| `MidiKeyboard` | `KeyboardView` | done (four octaves, click/drag, hold, light/dark keys) |
| `ModulationMeter` | `ModMeterView` | done |
| `ModulationButton` | `ModSourceButton` | done |
| `PatchSelector` / `PatchBrowser` | patch bar + browser in `vn-core-demo` | done |
| `FormantTuner` | `FormantTuner` + `XyPad` + response | done: the four-band board has one column per band with tune, resonance and level, beside the morph pad and response |
| `ModulationSlider` | `ModulationSlider` | done: a compact signed strip per route depth in the manager and the route editor |
| `ModulationHighlight` | `ModulationHighlight` | done: selecting a source paints a translucent arc/ring or rectangle highlight over every descriptor-bound destination control (knob, level bar, text slider, XY pad), with the signed depth in the accessible label; the destination overlay remains a second view |
| `GlobalToolTip` | egui hover tooltips | done; panel explanations use the new **i** button |
| `BpmSection` / `VolumeSection` | top-bar knobs | done |
| `ArpSection` | Arpeggiator card | done (more accessible than the mockup's top-bar-only ARP switch) |
| `FullInterface` modulation manager | Extra modulation + matrix + destination overlay | done as a page-based manager: selecting a source turns the matrix card into that source's destination list with depth strips, add-destination and remove actions; the full-window modal is a recorded non-goal (see section 5) |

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
- Mouse cursors revised: knobs and sliders use resize cursors, envelope handles show a grab hand
  and a closed hand while dragging, step bars show vertical resize, XY pads
  show crosshair while hovering and grabbing while dragging.
- All existing controls and descriptor bindings are retained; the info button is exposed as an
  accessible button with the full explanation as its label.

## 4b. Work completed in the U1.8 Helm widget parity and density pass

- `ModulationHighlight` is a pure-safe painting primitive. The Synth frame publishes the selected
  source's route depths; every descriptor-bound destination control (knob, `TextSlider`,
  `LevelBar`, `XyPad` axis) paints a translucent highlight with the signed depth and exposes it
  in its accessible label. The destination overlay and the matrix-row highlight remain.
- Selecting a source turns the matrix card into a page-based modulation manager: that source's
  destinations appear with signed depth strips, each can be removed, and **Add destination**
  offers only valid free targets. With no source selected, **Edit routes** expands the full
  route editor; the modal full-window manager is not reproduced (section 5).
- `ModulationSlider` is the dedicated compact signed strip used for every route depth. The
  matrix now addresses the voice and shared depth tables by their own row index instead of the
  mixed route-list index.
- `FormantTuner` is the dedicated four-band board (tune, resonance, level per band) beside the
  XY pad and response; every band control remains descriptor-bound.
- `TextSlider` gives unison voice counts (and any future text-slider parameter) a compact
  horizontal control with drag, arrow, double-click, accessible-slider and non-finite policy.
- Density and clamping: the `Knob` tightens its top/side padding and label/value depth before
  stepping the dial down toward the 24 px hit target; cards reduce padding below 280 px; the
  oscillator controls column, mixer bars, LFO sub-cards and the instrument-bar control row
  clamp their widths/gaps before wrapping or stacking. Generic linear/log sliders no longer
  force a 120 px minimum.

## 4c. Follow-up visual pass toward the Helm/mockup surface

- The Audio screen is its own surface: the shell does not draw a page heading above it, the
  one-tab strip is gone, and the screen fills the available content width. On Synth the
  instrument bar is the only bar: its patch card carries the live rate/stereo/state chips and
  the Open/Close/Refresh device actions. The older Signal and Analysis tabs keep the compact
  bar.
- The Helm six-column board engages from 1,050 px of content width, so the reference-sized
  desktop window shows the Helm shape instead of the two-column fallback.
- Card headers keep the title and truncate the metadata to the remaining width; the LFO,
  oscillators, envelopes and step cards keep their primary controls visible and move secondary
  controls into their **…** menus. The oscillator unison count is a narrow stacked
  `TextSlider`; the shared row carries Cross mod and the two spreads; Harmonize sits in each
  oscillator header.
- The modulation matrix's full editor is collapsed behind **Edit routes** until opened; the
  effects inspector is collapsed until an effect name is clicked. Selecting a modulation source
  still opens the page-based manager. The extra modulation card keeps the source buttons'
  level line instead of a separate meter table.
- The step editor draws active steps with step numbers; the knobs use the tighter margin and
  type scale. The refreshed reference and narrow captures are in
  [`screenshots/`](screenshots/).
- The top bar stays fixed; only the instrument surface scrolls. Menu triggers and combo
  hover/selection use the suite palette (no neutral-grey egui surfaces), the compact `…`
  trigger shrinks to its glyph, waveform/response/envelope/LFO/scope views no longer paint
  grids or centre lines over their curves, and the ADSR editor uses stable per-frame drag
  deltas with the release handle at the sustain plateau's end.
- A spacing pass restores the mockup's card inset and inter-card gap, moves OSC 2 ratio to the
  oscillator menu and Shelf gain/DC blocker to the filter menu, shortens the LFO sub-card
  headers, and truncates the Edit routes helper text so the board keeps its geometry without
  widening at narrow desktop widths.
- **Actual Helm pass:** the real Helm screenshot (tytel.org) was used as the structural
  reference. The top band is now oscillators above split Sub/Mixer, feedback above filter with
  the modulation matrix, and effects above extra modulation and the arpeggiator; three wide
  envelopes span the next band; the LFO and step cards share the next row; and the footer is
  2/6 voice controls beside a 4/6 keyboard. This closes the earlier "exact Helm-window panel
  split" difference for the top-level grouping; the effects card and extra engine cards keep
  their documented workflow exceptions.

## 5. Remaining deferrals

1. **Five separate effect cards.** Helm draws Distortion, Delay, Reverb, Formant and Stutter as
   separate right-hand modules. This page keeps the five-node effects rail with one
   click-to-open inspector, while the six-column band around it follows Helm; this is a
   workflow choice, not an engine or control gap.
2. **Full-window modulation modal.** The page-based manager (selected source, highlights,
   in-place depths, add/remove) is the accepted workflow; reproducing Helm's modal presentation
   is a recorded non-goal.
3. **One-to-one Helm chrome and skin.** Patch/save chrome and the vn-core theme, fonts and egui
   typography are intentionally not copied; geometry, hierarchy and interaction match instead.
   Numeric controls that Helm draws as text sliders may still be dials where the dial reads
   equally well (unison counts are the delivered exception).
4. **Engine-law deltas** listed in section 3 (deliberate records, not UI defects).

## 6. Where this sits in the development plan

- **2026-12-17:** U1.1a–U1.8 are delivered on `dev`; the 0.5.6 release candidate is held on
  `dev` without a PR or tag at the user's request. The actual Helm six-column board, the mockup
  panel structure, info buttons, `LevelBar`, pointer cursors, the U1.8 parity/density work and
  the follow-up visual passes above are in the tree, with the headless tests and refreshed
  reference/narrow captures.
- The engine's measured Helm deltas (section 3) are a separate record: they are not waiting on
  this UI slice.

## 7. Scaling and tight-width work (U1.8)

- **Scale before hiding.** The Synth page is checked headlessly at 100/125/150/200% and at the
  narrow and tight widths; the real-window captures use the host's 150% scale. Controls stay
  readable and reachable while a card tightens its own padding and gaps before it wraps or
  stacks.
- **Knob margins.** A tight row now shrinks the knob's top/side padding and label/value depth
  first, then steps the dial down, never below the 24 px hit target; the descriptor label,
  value and accessible metadata stay intact. The compact projection is a layout choice, not a
  new parameter model.
- **Fixed columns.** The 138 px oscillator controls column, the four mixer bars, the three LFO
  sub-cards and the instrument-bar control row clamp their widths/gaps at the reference shape
  and shrink before stacking. The same rule applies to `LevelBar`, selectors, envelope/step
  editors, the XY pad and the keyboard; generic sliders no longer force a 120 px minimum.
- **Tests and captures.** The scale, tight-width, manager/highlight, slider, tuner, accessibility
  and gesture tests are green. The refreshed capture pair is
  [`screenshots/audio-synth-reference.png`](screenshots/audio-synth-reference.png) and
  [`screenshots/audio-synth-narrow.png`](screenshots/audio-synth-narrow.png). The existing
  draw-time baseline (1.317 ms/frame at 1360 × 4600 and 1.188 ms/frame at 700 × 7600) remains
  the comparison point; U1.8 did not change the render path.

## 8. Pure safe Rust scope

The delivered U1.8 widgets and density work are control-side `vn-ui`/`vn-core-demo` changes.
`unsafe_code = "forbid"` stays; no JUCE, C++, Helm source, skin, font or other GPL asset is
introduced. `vn-ui` paints with egui and does not touch the engine, device, network or
filesystem. The engine's `vn-audio` render path keeps its no-allocation/no-lock/no-log contract;
the modulation highlight and manager are UI projections over the existing engine route model
rather than new audio-path behaviour. Each new widget has a pure-Rust implementation, a headless
interaction test, an accessible role/label where applicable and a documented non-finite/bounds
policy.
