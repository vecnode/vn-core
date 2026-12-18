# Audio page — Synth, with the older Signal & mixer and Analysis views kept in code

The Audio page currently exposes **one view, the Synth instrument** (the Helm-shaped surface),
with no tab strip. The older **Signal & mixer** test page and the **Analysis** spectrum page
remain in the code and their tests, but they are not reachable from the page for now. This note describes what
the page actually does. The engine contract is in [`AUDIO.md`](AUDIO.md) and [`AUDIO-SYNTH.md`](AUDIO-SYNTH.md);
the current Synth design reference is [`mockups/audio-helm.html`](mockups/audio-helm.html)
(values are illustrative) with [`mockups/audio-helm.png`](mockups/audio-helm.png) beside it.
The execution plan for the mockup-parity pass and the widget hardening is
[`AUDIO-UI-PLAN.md`](AUDIO-UI-PLAN.md). What is already done and what is still missing against
Helm's widgets and panels is tracked in [`AUDIO-HELM-PARITY.md`](AUDIO-HELM-PARITY.md).

## 1. Synth tab

The Synth tab runs its own prepared 32-voice graph, separate from the Signal & mixer graph.
The page is built from the parameter descriptors the engine publishes, so a control's range
and label come from the same place as its target.

- **Surface chrome** — the Audio screen is its own surface: the shell does not draw a page
  heading above it and there is no one-tab strip. On Synth the instrument bar is the only top
  bar: its patch card carries the Synth label, the live rate/stereo/output-state chips and the
  Open/Close/Refresh device actions, so the mockup's single-bar shape is preserved. The older
  Signal and Analysis tabs keep the separate compact status bar. The host rail and application
  top bar remain. The screen fills the available content width, the top bars stay fixed, and
  the instrument surface below them scrolls in its own vertical area.
- **Themed interactions** — menu triggers (including the compact `…` buttons and Add
  destination) use the kit's mask/menu surface rather than egui's neutral grey; the closed and
  open combo box hover/selection use the accent palette; the compact `…` button now keeps a
  doubled 24 px hit width. The waveform, response, envelope, LFO and scope views no longer paint
  graph grid, centre lines, filled shadows or a cutoff guide over their curves.
- **Light theme** — the graph tracks, slider rails, mixer bars, matrix depth strips and knob
  rings use the palette's borders so the controls keep their edges on white cards; the page is
  covered by a light-theme render test. Scrollbars are solid 12 px theme rectangles with a 2 px
  corner radius and a 36 px minimum handle, using the `scroll`/`scroll_hover` tokens, for both
  vertical and horizontal scroll areas.
- **Modals** — the patch browser, folder prompt, downloader rules and PDF preview all use the
  shared modal surface. Its header is compact: 14 px title, 16 px close chip, 8 px vertical
  padding and a 6 px gap before the body. The patch browser is a modal rather than a floating
  window.
- **ADSR drag panel** — the envelope editor records the handle and graph scale when a drag
  starts and applies per-frame pointer deltas (Shift makes it finer), so the graph does not
  jump or re-scale under the pointer. The four handles are the attack peak, decay endpoint,
  sustain midpoint and release start; the release handle sits where the sustain plateau ends and
  dragging it horizontally changes the release time.
- **Instrument bar** — patch mark, editable patch name and bank meta, Browse, Save and an Info
  button; a second row with the rate/stereo/output-state chips and the device actions; an
  output scope with the current dBFS peak; Volume, BPM, Voices and ARP controls. Browse opens the
  four-column patch browser; selecting a patch loads it and each row offers Delete. Save writes
  the current `SynthPatch`; the patch document stores controls, not graph keys or audio state.
  "Panic · all notes off" in Voice · Dynamics is the panic path.
- **Patch browser** — Banks (Factory and User with counts), Folders (multi-select; any number of
  folders may be active), Patches (search, load and Delete) and Patch info (name, bank, folder,
  read-only state). The 24 factory patches are grouped for presentation as Pads, Leads, Bass,
  Keys and Rhythmic; user patches live in Saved. Author and licence are shown as not stored
  because patch metadata remains the deferred P3 work.
- **Info panel** — the Info button opens a modal with Animate Graphics (off returns the shell to
  its quiet repaint cadence and stops pushing the live voice traces), Window size (current
  percentage plus 100/125/150/200% presets), Audio output (device, rate/buffer and device
  actions) and Active MIDI inputs. **Check for Updates** is visible but disabled: update checks
  stay out of scope (X2) so `vn-net` remains separate.
- **Helm board** — the top band is the actual Helm six-column measure split into three
  2-column groups: oscillators above a split Sub/Mixer pair; feedback above filter with the
  modulation matrix filling the middle group; and effects above extra modulation and the
  arpeggiator in the right group. The next band holds the three envelopes side by side, each
  with a wide graph and a 2×2 A/D/S/R cluster; the LFO and step cards share the row below, and
  the footer is 2/6 voice controls beside a 4/6 keyboard. At 1,050 px and below the older
  responsive grid (two columns, then one) remains. The arpeggiator is a compact card in the
  right top group (pattern and On switch share the first row; the redundant inner label and
  tempo caption are gone), and every existing control remains reachable in the board, footer,
  Voice · Analysis strip or arpeggiator card.
- **Panel headers and the info button** — every panel header carries its title, its metadata and
  an **i** circle. Hovering the circle shows that panel's explanation (also exposed as the
  button's accessible label); the explanation is no longer painted under the controls, so the
  panel body is only its actual controls. A few dynamic status lines remain where they are live
  state rather than help text.
- **Oscillators card** — two oscillators with waveform, transpose, tune, unison, detune,
  spread and harmonize, plus cross-modulation, sync, pulse width and saturation. Each
  oscillator is laid out like the mockup: its header carries the waveform and harmonize
  controls, the wave preview sits at left and the controls wrap in the right-hand column. The
  waveform selector cycles on a primary click and rewinds on a secondary click (wrapping at both
  ends; arrow/Home/End keys work when focused); the same cycler is on OSC 2, the Sub waveform
  and each LFO's waveform menu. The unison count is the compact stacked `TextSlider`; the shared
  row shows cross-mod and the two spreads, with Sync, Pulse width, Saturation and OSC 2 ratio in
  its menu.
- **Sub and Mixer cards** — the Helm-side pair: Sub owns waveform, octave and shuffle; Mixer
  owns the four levels as vertical `LevelBar`s for OSC 1, OSC 2, SUB and NOISE. The fallback
  layout still combines them in one card below 1,050 px.
- **Feedback card** — the Helm-style one-period feedback loop with amount, transpose and tune.
- **Arpeggiator** — the compact card sits in the right top group; its switch is also in the top
  instrument bar. It owns held keyboard notes while enabled and schedules them through the
  allocator. The card uses one row for the pattern and On switch, then sync/trigger and
  Octaves/Gate.
- **Envelopes** — amplitude, filter and modulation envelopes, each with a draggable ADSR
  editor. In the wide Helm board the graph sits beside a 2×2 ADSR cluster plus the delay, hold
  and curve menu; narrow layouts keep the four knobs below the graph.
- **Filter** — response view, cutoff, Q, drive, keytrack, pass blend and filter-envelope depth,
  then the 1-pole/biquad type and form selectors; shelf gain and the DC blocker sit in the menu
  beside the knobs. The response view is drawn from the same parameters. The header's top-left
  power button turns the filter off with the engine's `Off` response and restores the last
  response when turned back on.
- **Effects** — the five-node master tail: Distortion, Delay, Reverb, Formant and Stutter. A
  compact rail carries each node as a bypass toggle and an uppercase name cell; clicking a name
  opens or closes the inspector with that node's full parameters. Delay time, stutter repeat and stutter
  resample can run free or follow the tempo with a synced division. The Formant inspector has
  the X/Y vowel pad, a dedicated four-band `FormantTuner` board for tune (semitones), resonance
  (percent of the morphed Q) and level (decibels), and a four-band response view drawn from the
  node's own equations.
- **LFOs** — two shared mono LFOs and one per-voice LFO with waveform, rate, depth, phase,
  sync/division and the shared LFOs' free/retrigger/playhead choice. The three LFOs sit in
  side-by-side sub-cards like the mockup; rate and depth are the primary knobs and the sub-card
  menu holds waveform, sync, trigger and phase.
- **Modulation matrix** — the route editor: the matrix table shows the selected source's
  highlighted rows. With no source selected, **Edit routes** expands the full editor: each row
  is a source dropdown, a target dropdown, a signed `ModulationSlider` depth strip and a remove
  control; the depth row also
  states the target's full-scale value and unit. Selecting a source turns the card into that
  source's page-based modulation manager with one destination row per route, its depth strip,
  remove, Overlay and an **Add destination** menu that offers only valid free targets. "Add
  route" adds a valid, non-duplicate pair with depth zero. The default new patch has velocity →
  amplitude gain at 1.0 and step sequencer → cutoff at 0.5. A depth edit is live; a changed
  source or target, an added row or a removed row prepares and installs a new plan at a block
  boundary, and a running Synth graph reports that sounding notes were released. A per-route ⋮
  menu can remove every route to the same destination. The amplitude-envelope source is live at
  its control level.
- **Extra modulation** — the source buttons with the live block-rate value under each button
  (in the mockup order, including the source buttons' level lines). Selecting a
  source highlights its matrix rows and every descriptor-bound destination control elsewhere on
  the page (`ModulationHighlight`, with the signed depth in the accessible label). The buttons
  cover every source the engine declares, including the amplitude envelope, the shared and
  polyphonic LFOs, the step sequencer, the performance sources and MPE timbre.
- **Per-control modulation** — every modulatable control paints a route badge when any source
  reaches it. While a source is selected, dragging a compatible control (or pushing a level bar)
  adjusts that source's depth instead of the control's own value, a plain click connects it, and
  a double click removes it. The right-click menu offers Connect, Disconnect, Remove all
  modulation from this control, and Reset to default. The X/Y formant pad carries the same
  per-axis menu. The matrix and manager still list and edit every route; selecting a route's
  Overlay still shows the destination overlay with a signed bar per source.
- **Step sequencer** — a signed 32-step pattern, active-step count, tempo/division, smoothing
  and retrigger; the editor shows the active steps with step numbers, the primary knobs are
  Steps/Smoothing/Tempo, and a menu holds sync, division/free rate and trigger. Its value is a
  route source (add Step seq → Cutoff to use it).
- **Voice · Analysis** — a collapsible strip below the Helm board. Select one of
  the 32 voices and draw its amplitude, filter and modulation envelope histories, its
  poly-LFO history and its bounded waveform trace. The envelope and LFO histories are sampled
  from the lock-free readback once per UI frame; the waveform is the engine's decimated
  per-voice ring (every 8th output sample, 128 slots).
- **Voice · Dynamics and keyboard** — the Helm footer splits 2/6 voice controls and 4/6
  keyboard. Voice · Dynamics has the voice mode (poly/mono/legato), portamento, polyphony
  (1–32), velocity track, velocity, aftertouch, mod wheel, pitch bend and bend range,
  aftertouch/bend controls, the sustain pedal and Panic · all notes off. Clicking or dragging a
  key sends NoteOn/NoteOff to the active Synth graph (the page test clicks C3 and checks the
  allocator holds MIDI note 48); the card says that the output must be open to hear it. Opening
  the output now replaces the starter graph with the Synth graph successfully because the audio
  target table reserves 4,096 slots. Every factory patch is checked for a velocity-to-amplitude
  route and a buildable Synth graph; a keyboard drag emits NoteOff for the old key and NoteOn
  for the new one, and release closes the dragged-to note. The keyboard card has a Hold latch
  that shares the sustain state, a playable four-octave keyboard
  (C3–B6), the MIDI input selector, the MIDI/MPE byte field and
  rows for the MPE zone state, the RPN bend range and the hardware-capture status. Both the
  keyboard and the raw MIDI bytes go through the same channel-preserving parser and router.
  RPN 0 data entry sets the global bend range; RPN 6 configures the lower and upper member
  counts on the lower master (channel 1) and upper master (channel 16); CC 74 is a separate
  timbre source, with a channel-wide Timbre control in Voice · Dynamics.
- **Widgets** — the audio kit now follows the mockup's control language while keeping every
  existing control: a knob with a conic value ring, dark radial dial and pointer; a second
  amber-ringed knob type for modulation/amount controls (cross modulation, feedback, filter
  resonance, envelope depth, velocity track); a 25 px small knob for the top bar, LFO, step and
  arpeggiator rows; a 22 × 12 toggle; compact 2 px-radius selectors; the effects-rail
  toggle/name cells; gradient step bars with an amber playhead; a Source/Destination/Amount
  matrix header; three-column modulation-source buttons with a live level line; and a light
  white-key / dark black-key keyboard. Waveform, filter-response and LFO previews are curve-only
  (no filled shadow); the mixer uses the new `LevelBar` (Helm's vertical linear bar) with
  click/drag, arrow keys and a value tooltip. Cursors now say what a control does: knobs and
  sliders resize, envelope handles show a grab hand (and a closed hand while dragging), step
  bars resize vertically, and the XY pad shows a crosshair while hovering and a grab hand while
  dragging.

The Synth tab installs its prepared plan at the next block boundary. The older Signal & mixer
and Analysis views still exist in code for a later tab; they are not part of the current page.

## 2. Signal & mixer (kept in code, not currently offered)

The older two-voice test page: each voice has a source, an ADSR envelope, gain and pan; a
mixer, master gain, DC blocker and one-pole/biquad filter follow. A source's waveform can be
sine, triangle, square, saw, saw down, pulse, the step/pyramid families, filtered white, pink
or brown noise, DC, an impulse train or a logarithmic sweep. The page opens the device with
the voices gated closed; `Play signal` opens them and `Stop signal` closes them without closing
the stream. A prepared filter replacement can be installed with a cut or an equal-gain fade,
with the apply/discard controls and a transition label.

The page's stereo meter shows per-channel peaks, a decaying peak hold and latched clip count.
The hold and latch stay on the control side.

## 3. Analysis (kept in code, not currently offered)

The analysis tab reads the bounded output tap: the worker opens the output with the tap,
`AudioUi` drains at most `SPECTRUM_DRAIN_FRAMES` per UI frame, and one `SpectrumAnalyzer` per
engine channel computes a 512, 1024, 2048 or 4096-frame power-of-two window with a periodic
Hann window and off/50/75/90% per-window power smoothing. The chart has a log-frequency axis,
a dBFS grid, optional peak marker and a no-data state. The tab also states the sample rate,
block size, engine state, latency/clock facts, the session path that actually runs and the
spectrum's claim limits.

## 4. Visual verification, DPI and performance (U1.7)

- **Real-window captures.** The Synth page was captured from the running `vn-core-demo` window
  on 2026-12-18 (Windows, host scale 150%) at the reference content width and at a narrow
  content width: [`screenshots/audio-synth-reference.png`](screenshots/audio-synth-reference.png)
  and [`screenshots/audio-synth-narrow.png`](screenshots/audio-synth-narrow.png); the same
  board in the light theme is
  [`screenshots/audio-synth-light.png`](screenshots/audio-synth-light.png). The captures were
  refreshed after the U1–U5 pass and show the Info button and filter power toggle. The reference window
  is 1684 px wide (about 1360 px of content after the shell rail); the narrow window is
  1440 px (about 1100 px of content) and uses the Helm-shaped six-column board. The captures
  are the window's own painted output, not a composited mockup.
- **Helm comparison.** The actual Helm screenshot (tytel.org) uses a six-column board: three
  2-column groups at the top, three envelopes across, then LFO/step modules and a voice/keyboard
  footer. The page now follows that measure, with separate Sub and Mixer cards, the modulation
  matrix and arpeggiator filling the shorter top groups, wide envelope graphs with A/D/S/R
  controls beside them, and a 2/6–4/6 voice/keyboard footer. The supplied mockup remains the
  source for the vn-core palette and its compact instrument-bar treatment. The Audio screen has
  no shell page heading or one-tab strip; its top bar carries the status chips and device
  actions, and the cards put non-mockup secondary controls in small menus so the primary
  surface keeps the Helm density. Recorded deltas that remain: the mockup and Helm have no app
  host top bar or shell rail; the page has extra engine cards (Arpeggiator, Voice · Analysis)
  they do not show; the route editor is an expanded editor reached by **Edit routes** rather
  than the mockup's read-only rows; the effects inspector opens on a rail click; and egui's
  font metrics differ from both references. The older Signal & mixer and Analysis views are
  kept in code but are not reachable from the surface. The remaining Helm interface gaps are
  the H1–H14 table in [`AUDIO-HELM-PARITY.md`](AUDIO-HELM-PARITY.md), ordered in
  [`AUDIO-UI-PLAN.md`](AUDIO-UI-PLAN.md).
- **DPI guard.** `vn_ui_test::draw_scaled` runs the Synth page at 100%, 125%, 150% and 200%
  pixels per point and checks the primary cards still paint; a tight-width geometry test and
  the narrow/small-width tests assert no text runs past the page. The real-window capture uses
  the host's 150% scale. A physical 100%/125% monitor pass is not automated.
- **Density is adaptive (U1.8 and follow-up).** The `Knob` reduces its top/side padding and
  label/value depth before stepping the dial down, never below the 24 px hit target; cards
  tighten their padding below 220 px and their row spacing; the oscillator controls column,
  mixer bars, LFO sub-cards and instrument-bar row clamp their widths/gaps before stacking;
  generic sliders no longer force a 120 px minimum. The surface uses the Helm six-column board
  from 1,050 px of content width. Descriptor binding, value text, accessible labels and the
  value model are unchanged; hidden secondary controls remain reachable in their menus. The
  refreshed reference/narrow captures record the result.
- **Performance.** The ignored test
  `pages::audio::tests::measure_the_synth_draw_loop` reuses one headless context and window
  and measured **1.317 ms/frame at 1360 × 4600** and **1.188 ms/frame at 700 × 7600** on the
  2026-12-17 host in a debug build (`cargo test -p vn-core-demo measure_the_synth_draw_loop --
  --ignored --nocapture`). The page's own live state is bounded: the two voice histories are
  96 fixed samples, the waveform trace is 128 fixed slots per voice, and the readback tables
  are fixed atomics. egui still allocates its per-frame layout and paint scratch; that is not
  claimed as allocation-free. No page state grows per frame.

## 5. Limits and honest statements

- **Analysis sides and windows.** L or R is selectable; Mid/Side and dual-trace are not.
  Windows are 512, 1024, 2048 or 4096 frames with a periodic Hann window; there is no
  zero-padding or overlapping-window mode. Smoothing is a deterministic per-window power
  average, not a visual decay. The settings are per session, not persisted.
- **The tap is bounded.** A full ring drops frames and the page shows the dropped count; it
  does not hide a gap. The tap is after the graph and before device sample conversion. The
  analyzer does not run in the audio callback.
- **The spectrum is not a calibrated measurement.** The chart's 20 Hz–20 kHz axis and
  −120..0 dBFS range are reference axes; no hardware claim is made.
- **The per-voice waveform trace is a short decimated window.** It keeps the latest 128 points,
  one every 8th output sample, in a lock-free atomic ring; it is not a per-sample capture and a
  reader can see one sample from the previous pass while the writer wraps. The poly-LFO trace
  is block-rate, from the same readback as the mod meters; the amplitude-envelope slot is the
  control level and is also a matrix source.
- **MPE and RPN are parsed, not a full MPE implementation.** RPN 0 sets one global bend range
  (per-member bend ranges are not stored); RPN 6 sets session-only lower/upper member counts,
  and an unconfigured page keeps the legacy channel-per-note member mapping. MPE timbre (CC 74)
  is a separate per-voice source, but master-channel timbre is shared across voices and neither
  the zone configuration nor the timbre source has a patch-document field yet. Hardware capture
  is shown by the connected port and a routed-message count; no hardware run is part of the
  automated suite.
- **Matrix routes are fixed for a prepared plan.** The route editor changes sources, targets
  and rows, but that requires a new plan; a running Synth graph is cut and its sounding notes
  stop. Depth is live. R1/R2 targets are gain, cutoff, the envelope times, oscillator
  pitch/levels/shape/feedback, filter resonance/blend/drive/keytrack/envelope depth and
  per-voice LFO rate/depth. R3 adds the shared matrix, the shared performance source and the
  shared LFO, effect and master gain targets, offered only from mono sources. R4a adds the
  amplitude envelope as a poly source at its control level; the Helm evidence half of R4 is
  recorded in [`AUDIO-HELM.md`](AUDIO-HELM.md). See [`AUDIO-ROUTING.md`](AUDIO-ROUTING.md).
- **The effects are a master tail.** The order is distortion, delay, reverb, formant and
  stutter after the voice sum; formant/stutter are not per-voice placements.
- **The arpeggiator runs on the control side.** The step sequencer is sample-rate; an extreme
  arp rate or a stalled UI can make a note late.
- **No hardware MIDI capture in the automated suite.** The OS input selector opens a port
  through the worker, and the byte field uses the same parser; hardware runs are evidence
  outside the tests.
- **No plugin hosting.** VST/AU/LV2/CLAP hosting is deferred by product decision.
- **No external patch import and no editing of factory patches.** The bank is the factory list
  plus names saved under the application data folder. Saving under a new name is the Save As
  path; the factory bank is read-only and its names are refused by Delete.

## 6. Tests

- **UI kit (`vn-ui`)** — the pure audio widgets: parameter-bound knob, selector, slider and
  switch, waveform, filter response, envelope editor, LFO, scope, step sequencer, modulation
  matrix, modulation meter, voice meter and playable keyboard. Preview helpers are pure and
  deterministic.
- **Reference application** — the Synth tab and the code-only Signal/Analysis views draw without a device; the Synth tab's instrument
  bar, Helm six-column bands, split oscillator/sub/mixer/feedback cards, filter form and header
  power toggle, effects rail and inspector, aftertouch, two shared LFOs plus the per-voice LFO,
  route editor and extra-modulation source buttons/meters with the R1/R2 target catalogue,
  waveform click cyclers, per-control modulation badge/menu/drag and the page-side route actions,
  three envelope editors, allocator policy, Hold latch, MIDI/MPE byte parser, RPN bend range and
  MPE zone routing, the formant XY pad/four-band tuner/response, the destination overlay, the
  per-voice waveform and LFO traces, step editor, Info panel, four-column patch browser with
  bank/folder/patch info, patch search and delete, patch round-trip, route migration, factory
  bank, selected-voice envelope history, reference/narrow/tight/small-width layouts, the
  100/125/150/200% scale guard, the single-tab Audio page, the modulation manager/highlight and
  accessible primary controls are covered headlessly. The patch bank has its own host tests with
  a temporary data folder, including the factory-delete refusal and the factory/user/shadowed
  catalogue membership.
- **Spectrum** — `vn-audio-analysis` tests sine/two-tone/DC calibration, streaming parity,
  window sizes, smoothing, reset, allocation-free `push`, malformed configuration and
  non-finite input; the chart and tap have their own tests.
