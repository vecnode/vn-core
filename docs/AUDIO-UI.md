# Audio page — Synth, with the Signal test bench and Analysis reachable from Info

The Audio page opens on the **Synth instrument** (the Helm-shaped surface), with no page tab
strip. Inside that surface a small **Board / Routes / Voice** selector moves the non-Helm
controls off the main board. The Info panel reopens the older **Signal & mixer** test bench and
the **Analysis** spectrum view, and each carries a **← Synth** button back to the instrument.
This note describes what the page actually does. The engine contract is in
[`AUDIO.md`](AUDIO.md) and [`AUDIO-SYNTH.md`](AUDIO-SYNTH.md);
the current Synth design reference is [`mockups/audio-signal-deck.html`](mockups/audio-signal-deck.html)
([dark](mockups/audio-signal-deck.png), [light](mockups/audio-signal-deck-light.png)): a
focus-mode board with a clickable signal-path rail and a compact selected-source modulation
monitor. It is now implemented by the Synth page; the reference's illustrative patch data is
not baked into the app. The execution plan for the parity pass and the widget hardening is
[`AUDIO-UI-PLAN.md`](AUDIO-UI-PLAN.md). The closed Helm UI difference list is
[`AUDIO-HELM-PARITY.md`](AUDIO-HELM-PARITY.md). The earlier `audio-helm`, `audio-a2`,
`audio-meter`, `audio-mixer` and `audio-studio` mockup files were retired when the Signal Deck
became the design reference.

## 1. Synth tab

The Synth tab runs its own prepared 32-voice graph, separate from the Signal & mixer graph.
The page is built from the parameter descriptors the engine publishes, so a control's range
and label come from the same place as its target.

- **Surface chrome** — the Audio screen is its own surface: the shell does not draw a page
  heading above it and there is no one-tab strip. On Synth the instrument bar is the only top
  bar: it carries the patch block, the output monitor (scope, per-channel meters and live
  state), the device-status popover, Volume/BPM and the ARP strip. The older Signal and
  Analysis tabs keep the separate compact status bar. **Synth focus mode** is optional and off by default: the host rail and application
  top bar remain, so the other pages stay reachable while Audio is open. The Info panel switch
  toggles the mode; when active it hides the host rail and top bar through
  `Chrome::set_focus_mode`. The instrument bar always shows the vn-core / Audio · Synth brand
  block, so the deck reads like the mockup both with the rail visible and when focus mode hides
  the suite chrome. The screen fills the available content width, the top bars stay fixed, and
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
- **Modals** — the patch browser, Helm file exchange, folder prompt, downloader rules and PDF
  preview all use the shared modal surface. Its header is compact: 14 px title, 16 px close
  chip, 8 px vertical padding and a 6 px gap before the body. The patch browser uses the
  window-sized modal variant (`modal::Size::window`), so it owns nearly the whole content area
  instead of floating as a compact dialog. The Helm file modal is a compact dialog with a path
  field, the direction's action and Cancel; the page sends the path to the host action.
- **ADSR drag panel** — the envelope editor records the handle and graph scale when a drag
  starts and applies per-frame pointer deltas (Shift makes it finer), so the graph does not
  jump or re-scale under the pointer. The four handles are the attack peak, decay endpoint,
  sustain midpoint and release start; the release handle sits where the sustain plateau ends and
  dragging it horizontally changes the release time.
- **Instrument bar** — the mockup's 76 px command band: **one row at about 1,072 px of page
  content**, with the brand and patch over the monitor, device, master and ARP in a two-row
  fold below that, and the stacked layout below 760 px. The brand block paints the tile beside
  the two text lines and its divider on the right. The patch block carries a 40 px mark, the
  editable name between previous/next arrows, the derived bank/folder/count meta line, and
  Browse and Save; it no longer holds Export or Init, so the name and meta centre against the
  monitor header. The output **monitor** is a nested card: a bare scope (a centre line when
  there are no samples), two channel rows with their own bars and true dBFS peaks, and a
  LIVE/OFFLINE state dot. The flat device-status line says `open`/`closed` and the popover keeps
  the detailed `sounding`/`silent` state with a dot; the popover opens the rate/buffer chips
  plus Refresh, Close output and Open/Restart output. The page makes one automatic attempt to
  open the default output when it is first shown; a failed attempt leaves the page offline
  without retrying, and the manual actions remain in the popover. Volume
  and BPM knobs sit between the mockup's two wider rules, and BPM prints the tempo without
  repeating its label. The ARP strip keeps the power switch, pattern, sync and division/free-
  rate dropdowns on its first line; Gate, Octaves or Free and the trigger sit on the second as
  compact monospace readouts (drag horizontally or use the arrow keys) so the strip is two
  short lines instead of dials. The right side follows the mockup closely: 8 px text in 20 px
  select boxes with 4 px corners and the thin line chevron, the compact ON/OFF switch, a 110 px
  master strip, and 27 px Info/theme actions; the theme action shows the mockup's selected
  accent tile while the light theme is active.
  Focus mode is toggled from the Info panel, not from an eye in the bar. The patch block
  carries no separate `Synth` label. Browse opens the window-sized four-column patch browser;
  selecting a patch loads it and each row offers Delete, and the browser's search row also
  holds **Init patch**. Save writes the current `SynthPatch`; **Export .helm** opens the Helm
  file modal for the current patch from the browser's Helm exchange row; the patch document
  stores controls, not graph keys or audio state. "Panic · all notes off" in Voice ·
  Dynamics is the panic path.
- **Signal test bench and WAV export** — the Info panel reopens the existing Signal & mixer
  test bench (two clean voices, ADSR, mixer and filter) and the Analysis view (spectrum,
  callback counters and late-callback diagnostics); the compact bar on those views carries a
  **← Synth** button back to the instrument. Info also writes two offline 48 kHz / 24-bit stereo
  WAVs: a two-second 440 Hz reference tone with short edge fades, and the current Synth patch
  held at C4 for 1.5 s with a 2 s tail. Both use the same engine block path as the live page
  and go to downloads (or the data folder). The test bench and the known tone are the vn-core
  side of a Helm comparison; the same patch or tone can be rendered in Helm for an A/B listen.
  The Analysis diagnostics count callbacks that arrive beyond the previous block's duration
  (1.5× plus 2 ms), and show the largest observed gap; a rising count beside audible dropouts
  points at callback starvation, while the idle-voice sleep keeps an idle Synth graph far below
  the real-time budget.
- **Patch browser** — a window-sized modal with Banks (Factory and User with counts), Folders
  (multi-select; any number of folders may be active), Patches (search, load and Delete) and
  Patch info (name, bank, folder, read-only state, editable save folder, author and licence).
  The 24 factory patches are grouped for presentation as Pads, Leads, Bass, Keys and Rhythmic;
  user patches are grouped by their stored folder (default Saved). The search row holds an
  **Init patch** action that resets to the default patch and closes the browser. A **Helm
  exchange** row offers **Import .helm**, **Export .helm**, **Import .helmbank** and
  **Export .helmbank**. The file
  modal takes a path (relative paths resolve under the user's home folder) and the host performs
  the read or write; there is no native file picker. The 24 factory patches remain read-only.
  The conversion is a control-set mapping, with its exclusions recorded in
  [`AUDIO-HELM-GAPS.md`](AUDIO-HELM-GAPS.md).
- **Info panel** — the Info button opens a modal with Animate Graphics (off returns the shell to
  its quiet repaint cadence and stops pushing the live voice traces), Synth focus mode, Helm
  neutral skin, Window size (current percentage plus 100/125/150/200% presets), Audio output
  (device, rate/buffer and device actions), Active MIDI inputs and a MIDI / MPE section with the
  MPE zones, RPN bend range, hardware-capture status and the hex field. **Check for Updates** is
  visible but disabled: update checks stay out of scope (X2) so `vn-net` remains separate.
- **Signal rail** — a compact strip between the instrument bar and the scrolling board lists
  `OSC`, `MIX`, `FILTER`, `AMP`, `FX` and `OUT` with live summaries (oscillator waves, source
  count, filter type/cutoff, envelope count, effects-on count and peak dB). Clicking a stage
  marks it active and accents the matching card; the filter is the initial stage. The strip also
  shows the selected modulation source and the Board / Routes / Voice views. The source chip is
  a button that cycles the selected source; the Keyboard Mod card remains the direct per-source
  selector. Board is the Helm surface, Routes holds the modulation matrix, destination overlay
  and all-source drawer, and Voice holds the per-voice analysis. The rail and view tabs replace
  the old separate View row, and both wrap on narrow widths.
- **Helm board** — the top band is split into three groups: oscillators over the split Sub/Mixer
  cards and the Feedback card on the left; Filter, Keyboard Mod and the Modulation monitor in the
  middle; Distortion, Delay, Reverb, Formant and Stutter as separate cards in the right group.
  The Modulation monitor lists the selected source's routes with signed depth bars and a count,
  with an empty-state prompt when no source is selected. The next band holds the three envelopes
  with wide graphs and A/D/S/R bars; below them, `MONO LFO 1`, `MONO LFO 2`, `POLY LFO` and the
  step sequencer share a four-column row. The footer is 2/6 Voice · Dynamics, 3/6 Keyboard and
  1/6 Portamento. At 1,050 px and below the responsive grid (two columns, then one) keeps the
  same reachability. The arpeggiator is not a board card; its strip lives in the instrument bar.
  The Keyboard card's left/right arrows shift the four-octave range one octave at a time, from
  C-1–B2 through C5–B8, and update its header metadata and range label; the default range is
  C3–B6. The theme control is the instrument bar's always-present action; focus mode is the
  Info panel's switch. The old board footnote and the keyboard card's inline MIDI/MPE rows are
  gone: the keyboard keeps the range toolbar, Hold, the hint and the playable keybed, while the
  MIDI/MPE diagnostics live in the Info panel.
- **Panel headers and the info button** — every module header has Helm's top-left power mark, a
  centered uppercase title and, where there is an explanation or metadata, an **i** circle on
  the right. Always-on modules paint the on mark as a static indicator; filter and the five
  effect cards are clickable bypass toggles. Hovering the circle shows the explanation and the
  title exposes the metadata/explanation in its hover and accessible label; the body paints only
  the controls. A few dynamic status lines remain where they are live state rather than help
  text.
- **Oscillators card** — one combined display shows the OSC 1 and OSC 2 shapes with the MOD
  control between them; below it, two aligned columns carry each oscillator's harmonize,
  waveform, transpose, tune, unison and detune controls. Spread, Sync, Pulse width, Saturation
  and OSC 2 ratio complete the card. The waveform selector cycles on a primary click and rewinds
  on a secondary click (wrapping at both ends; arrow/Home/End keys work when focused); the same
  cycler is on OSC 2, the Sub waveform and each LFO's waveform menu. The unison count is the
  compact `TextSlider`.
- **Sub and Mixer cards** — the Helm-side pair: Sub owns waveform, octave and shuffle; Mixer
  owns the four levels as vertical `LevelBar`s for OSC 1, OSC 2, SUB and NOISE. The fallback
  layout still combines them in one card below 1,050 px.
- **Feedback card** — the Helm-style one-period feedback loop with amount, transpose and tune.
- **Arpeggiator** — the ARP strip sits in the instrument bar rather than a board card. It owns
  held keyboard notes while its switch is enabled and schedules them through the allocator; the
  strip holds power/On, pattern, sync, division/free rate, Gate, Octaves and trigger.
- **Envelopes** — amplitude, filter and modulation envelopes, each with a larger draggable ADSR
  editor and A/D/S/R bar controls beside it; the delay, hold and curve menu stays beside the
  bars. Narrow layouts put the same bars below the graph.
- **Filter** — response view, cutoff, Q, drive, keytrack, pass blend, filter-envelope depth,
  shelf gain and the DC blocker, then the 1-pole/biquad type and form selectors; all of these
  are inline (the former `…` menu is gone). The response view is drawn from the same
  parameters. The header's top-left power button turns the filter off with the engine's `Off`
  response and restores the last response when turned back on.
- **Effects** — the five-node master tail is five cards: Distortion, Delay, Reverb, Formant and
  Stutter. Distortion, Delay, Reverb and Stutter share a 2×2 grid, with the Formant card
  spanning the group below them. Each card has its controls always visible and a header power
  toggle; there is no rail or inspector. Delay time, stutter repeat and stutter resample can run
  free or follow the tempo with a synced division. The Formant card has the X/Y vowel pad, a
  dedicated four-band
  `FormantTuner` board for tune (semitones), resonance (percent of the morphed Q) and level
  (decibels), and a four-band response view drawn from the node's own equations.
- **LFOs** — `MONO LFO 1`, `MONO LFO 2` and `POLY LFO` are separate cards in the LFO/step row.
  Each has a graph, frequency/tempo control and depth; its menu holds waveform, sync, trigger
  (mono LFOs) and phase.
- **Modulation matrix** — it lives in the Routes view, not on the Helm board. It is the route
  editor: the matrix table shows the selected source's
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
- **Keyboard Mod** — the main board's modulation card holds Helm's six performance sources
  (Aftertouch, Mod wheel, Note, Pitch wheel, Velocity, Random) in a 2×3 grid with the live
  block-rate value under each button. Selecting a source highlights its matrix rows and every
  descriptor-bound destination control elsewhere on the page (`ModulationHighlight`, with the
  signed depth in the accessible label). A **More sources** drawer on the card and the Routes
  view's **All modulation sources** card keep the remaining engine sources (gate, LFOs,
  envelopes, step sequencer and MPE timbre) reachable.
- **Per-control modulation** — every modulatable control paints a route badge when any source
  reaches it. While a source is selected, dragging a compatible control (or pushing a level bar)
  adjusts that source's depth instead of the control's own value, a plain click connects it, and
  a double click removes it. The right-click menu offers Connect, Disconnect, Remove all
  modulation from this control, and Reset to default. The X/Y formant pad carries the same
  per-axis menu. The Routes view's matrix and manager still list and edit every route, and its
  destination overlay shows a signed bar per source for a selected target.
- **Step sequencer** — a signed 32-step pattern, active-step count, tempo/division, smoothing
  and retrigger; the editor shows the active steps with step numbers, the primary knobs are
  Steps/Smoothing/Tempo, and a menu holds sync, division/free rate and trigger. Its value is a
  route source (add Step seq → Cutoff to use it).
- **Voice · Analysis** — the Voice view, not a board strip. Select one of the 32 voices and
  draw its amplitude, filter and modulation envelope histories, its poly-LFO history and its
  bounded waveform trace. The envelope and LFO histories are sampled from the lock-free
  readback once per UI frame; the waveform is the engine's decimated per-voice ring (every 8th
  output sample, 128 slots).
- **Voice · Dynamics, Portamento and keyboard** — the Helm footer splits 2/6 Voice · Dynamics,
  3/6 Keyboard and 1/6 Portamento. Voice · Dynamics has the voice mode (poly/mono/legato),
  polyphony (1–32), velocity track, velocity, aftertouch, mod wheel, pitch bend and bend range,
  the sustain pedal and Panic · all notes off; the separate Portamento card owns the glide type
  (Off/Auto/On) and glide time. Clicking or dragging a
  key sends NoteOn/NoteOff to the active Synth graph (the page test clicks C3 and checks the
  allocator holds MIDI note 48). Opening
  the output now replaces the starter graph with the Synth graph successfully because the audio
  target table reserves 4,096 slots. Every factory patch is checked for a velocity-to-amplitude
  route and a buildable Synth graph; a keyboard drag emits NoteOff for the old key and NoteOn
  for the new one, and release closes the dragged-to note. The keyboard card has a Hold latch,
  a playable four-octave keyboard (C3–B6), a left/right range toolbar and the click-or-drag
  hint. Its MIDI input selector, MIDI/MPE byte field, MPE zone state, RPN bend range and
  hardware-capture status moved to the Info panel so the deck matches the mockup. Both the
  keyboard and the raw MIDI bytes go through the same channel-preserving parser and router.
  RPN 0 data entry sets the global bend range; RPN 6 configures the lower and upper member
  counts on the lower master (channel 1) and upper master (channel 16); CC 74 is a separate
  timbre source, with a channel-wide Timbre control in Voice · Dynamics.
- **Widgets** — the audio kit follows the mockup's control language while keeping every
  existing control: a knob with a conic value ring, dark radial dial, center pin and direction
  marker dot; a second amber-ringed knob type for modulation/amount controls (cross modulation,
  feedback, filter resonance, envelope depth, velocity track, all LFO knobs); a 25 px small knob
  for the top bar, LFO, step, filter, oscillator and effect rows; a 22 × 12 toggle; compact
  selectors; gradient step bars with an amber playhead; a Source/Destination/Amount matrix
  header; modulation-source buttons with a live level line; and a light white-key / dark
  black-key keyboard. Knob labels paint in Inter uppercase and compact units (`st`, `ct`, `ms`,
  `%`); the module titles use the semibold Inter face. The card surface is 8 px rounded with a
  28 px header, and graph panels carry a 4 px radius and a 1 px border; waveform, filter-response
  and LFO previews remain curve-only. The mixer uses the new `LevelBar` (Helm's vertical linear
  bar) with click/drag, arrow keys and a value tooltip. Cursors now say what a control does: knobs and
  sliders resize, envelope handles show a grab hand (and a closed hand while dragging), step
  bars resize vertically, and the XY pad shows a crosshair while hovering and a grab hand while
  dragging.

The Synth tab installs its prepared plan at the next block boundary. The Info panel switches to
the Signal & mixer test bench or Analysis, each of which installs its own prepared graph or
leaves the Synth graph in place until the next start.

## 2. Signal & mixer (test bench, reachable from Info)

The older two-voice test page: each voice has a source, an ADSR envelope, gain and pan; a
mixer, master gain, DC blocker and one-pole/biquad filter follow. A source's waveform can be
sine, triangle, square, saw, saw down, pulse, the step/pyramid families, filtered white, pink
or brown noise, DC, an impulse train or a logarithmic sweep. The page opens the device with
the voices gated closed; `Play signal` opens them and `Stop signal` closes them without closing
the stream. A prepared filter replacement can be installed with a cut or an equal-gain fade,
with the apply/discard controls and a transition label.

The page's stereo meter shows per-channel peaks, a decaying peak hold and latched clip count.
The hold and latch stay on the control side.

## 3. Analysis (reachable from Info)

The analysis tab reads the bounded output tap: the worker opens the output with the tap,
`AudioUi` drains at most `SPECTRUM_DRAIN_FRAMES` per UI frame, and one `SpectrumAnalyzer` per
engine channel computes a 512, 1024, 2048 or 4096-frame power-of-two window with a periodic
Hann window and off/50/75/90% per-window power smoothing. The chart has a log-frequency axis,
a dBFS grid, optional peak marker and a no-data state. The tab also states the sample rate,
block size, engine state, latency/clock facts, the session path that actually runs and the
spectrum's claim limits.

## 4. Visual verification, DPI and performance (U1.7)

- **Real-window captures.** The Synth page was captured from the running `vn-core-demo` window
  (Windows, host scale 150%) at the reference content width and at a narrow content width:
  [`screenshots/audio-synth-reference.png`](screenshots/audio-synth-reference.png)
  and [`screenshots/audio-synth-narrow.png`](screenshots/audio-synth-narrow.png); the same
  board in the light theme is
  [`screenshots/audio-synth-light.png`](screenshots/audio-synth-light.png). The captures show
  the Signal Deck as the Audio page: the shell rail with the other pages, the host top bar, the
  instrument bar's brand block, patch mark, Info and theme actions, the signal rail, Modulation
  monitor, Feedback under the left oscillator group, compact effect and LFO cards, centered
  headers with power marks and the Board/Routes/Voice tabs inside the rail. The reference window
  is 1684 px wide; the narrow window is 1440 px (about 1100 px of content) and still uses the
  Helm-shaped board and keeps its instrument bar on one 76 px band, so the two-column and
  one-column board fallbacks are covered by the headless layout tests rather than this capture
  set. The updated one-band bar is also checked at 1,100 px of content, where the shell's rail
  leaves the reference window. The captures are the window's own painted output,
  not a composited mockup. The brand block is always present; focus mode is an opt-in view
  toggled by the Info panel switch. The Signal Deck mockup itself shows that focus-mode
  composition.
- **Signal Deck comparison.** The Helm board and the Signal Deck concept share three top
  groups, three envelopes, three LFOs plus the step sequencer and the 2/6 + 3/6 + 1/6 footer.
  The Rust page now follows the Signal Deck arrangement: the shell rail remains visible by
  default so other pages stay reachable; the action group carries Info and theme; the brand
  block and patch mark stay in the bar; focus mode is the Info panel switch; the rail focuses
  the matching card; Feedback sits in the left group; the Modulation monitor sits under Keyboard
  Mod; and the Keyboard card shifts its four-octave range. The instrument bar shares the patch
  name/meta, output monitor with per-channel meters, device status popover, Volume/BPM, the
  two-line ARP strip and the action group, all on one band at the reference width. The matrix and Voice · Analysis remain the Routes and Voice secondary views. **Synth
  focus mode** is optional and hides the shell rail/top bar for Helm-like window proportions; the
  optional neutral grey Helm skin applies only to the Audio page while vn-core remains the
  default. Recorded deltas that
  remain: the full engine control set makes the real page taller than the single-screen
  concept, so it scrolls; the route editor remains an expanded editor reached by **Edit
  routes** rather than Helm's read-only rows; MIDI Learn, multiple inputs, hot-plug and the
  patch metadata/Helm exchange are delivered, with hardware MIDI capture and the conversion
  limits recorded in [`AUDIO-HELM-GAPS.md`](AUDIO-HELM-GAPS.md); and egui's font metrics differ
  from both references. The Signal & mixer test bench and Analysis view are reachable from
  Info, with a route back to Synth. The Signal Deck's HTML and its dark/light captures are the
  current visual record; the
  H1–H14 and U1–U5 rows remain delivered in
  [`AUDIO-HELM-PARITY.md`](AUDIO-HELM-PARITY.md) and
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
- **The arpeggiator runs at audio rate.** Its node owns the step clock and voice allocator; the
  page only sends held-note changes and control targets. The step sequencer is a route source.
- **No hardware MIDI capture in the automated suite.** The OS input selector opens multiple
  ports through the worker, MIDI Learn uses the same parser, and the page retains a missing
  selection for hot-plug reconnect; hardware runs are evidence outside the tests. MIDI Learn
  bindings are session-only, and C1–C3 have no physical-device verification on this machine.
- **No plugin hosting.** VST/AU/LV2/CLAP hosting is deferred by product decision.
- **Helm exchange is best-effort, and factory patches are read-only.** `.helm` and `.helmbank`
  import/export are implemented as an application-level conversion layer with the limits listed
  in [`AUDIO-HELM-GAPS.md`](AUDIO-HELM-GAPS.md). The native bank remains the factory list plus
  user patches under the application data folder. Changing the patch name before Save is the
  Save As path; the factory bank is read-only and its names are refused by Delete.

## 6. Tests

- **UI kit (`vn-ui`)** — the pure audio widgets: parameter-bound knob, selector, slider and
  switch, waveform, filter response, envelope editor, LFO, scope, step sequencer, modulation
  matrix, modulation meter, voice meter and playable keyboard. Preview helpers are pure and
  deterministic.
- **Reference application** — the Synth tab and the Signal/Analysis views draw without a device; the Synth tab's compact instrument
  bar, Helm board groups, separate effect/LFO/Keyboard Mod cards, centered headers and power
  marks, module-header always-on versus bypassable states, envelope bars, the combined
  oscillator display, the footer split and Portamento module, Board/Routes/Voice views, the
  waveform click cyclers, per-control modulation badge/menu/drag and page-side route actions,
  the Info panel (including focus mode and the neutral skin), the window-sized four-column patch
  browser with bank/folder/patch info, aftertouch, two shared LFOs plus the per-voice LFO, route
  editor and source buttons/meters, three envelope editors, allocator policy, Hold latch,
  MIDI/MPE byte parser, RPN bend range and MPE zone routing, the formant XY pad/four-band
  tuner/response, destination overlay, per-voice waveform and LFO traces, step editor, patch
  search and delete, patch round-trip, route migration, factory bank, selected-voice envelope
  history, reference/narrow/tight/small-width layouts, the 100/125/150/200% scale guard, the
  single-page Audio surface, the modulation manager/highlight and accessible primary controls
  are covered headlessly. The patch bank has its own host tests with a temporary data folder,
  including the factory-delete refusal and the factory/user/shadowed catalogue membership. The
  shell has a test that focus mode hides the rail and top bar while the page still draws.
- **Spectrum** — `vn-audio-analysis` tests sine/two-tone/DC calibration, streaming parity,
  window sizes, smoothing, reset, allocation-free `push`, malformed configuration and
  non-finite input; the chart and tap have their own tests.
