# Changelog

The suite follows a single workspace version: every crate is released together.

## 0.8.0 — Installer UI implementation (2026-12-25)

### Added

- **`vn-installer-ui` renderer** — the product crate now contains the real VST Craft
  Installer interface: its palette, Schibsted Grotesk type scale, drawn icons and controls,
  rack layout, plug-in browser, preview pane, install/update confirmation, setup and removal
  prompts and running-DAW warning. The crate depends on `egui`; the window runtime and
  preview-decoding cache stay in the installer.
- **View and intent contract** — `InstallerView` carries resolved display data (catalogue,
  status, job, log, banners, folders, previews and overlays) and `Intent` carries requests
  back. The crate has no filesystem, network, process or installer dependency and remains in
  the purity audit.
- **Moved product typeface** — Schibsted Grotesk and its SIL OFL 1.1 text now live beside
  the interface crate that uses them.

### Changed

- **Installer cutover** — `VST_Craft_Installer` now draws through `vn-installer-ui`, keeps
  only state, policy, worker operations and the view/intent adapters, and no longer carries
  its own UI module or rack-layout source.

### Upgrading

- No existing workspace API changes. `vn-installer-ui` is new in the 0.7/0.8 line and its
  contract may still be reshaped by the installer.
- Distributors of the reference application should include the Schibsted Grotesk OFL notice
  when they ship the installer-interface crate.

## 0.7.0 — Installer UI boundary (2026-12-25)

### Added

- **`vn-installer-ui` scaffold** — the product interface for `VST_Craft_Installer` now has
  a crate in the workspace. The 0.7.0 crate is deliberately a scaffold: it has no renderer
  or UI dependency yet. [`docs/INSTALLER-UI.md`](docs/INSTALLER-UI.md) fixes the ownership
  boundary: the installer supplies borrowed display data and owns all policy and I/O; the
  crate will own the rack layout, product theme and dialogs and return intents. The first
  renderer slice adds only the view and action types it actually uses.
- **Installer UI exception** — the maintainer admitted the crate ahead of a second consumer
  as a deliberately product-specific exception. It is recorded in `PLAN-NODES.md` §4:
  `vn-ui` stays generic, while `vn-installer-ui` may name the installer's concepts.

### Upgrading

- No existing API changes. Do not depend on `vn-installer-ui` for drawing yet; the first
  rendered surface lands in a later release. `VST_Craft_Installer` keeps its current UI code
  until each replacement slice is accepted.

## 0.6.0 — MIT OR Apache-2.0 (2026-12-25)

### Changed

- **Licence** — all first-party source code and documentation in the workspace is now
  available under either the MIT licence or Apache-2.0, at your option. This includes the
  audio crates and the reference application; the previous MIT-only audio exception is
  retired. `LICENSE-APACHE` and `LICENSE-MIT` replace the AGPL licence text, and the Cargo
  metadata, `NOTICE`, README, architecture documents and dependency allow-list agree on
  `MIT OR Apache-2.0`.
- **Release files** — the distribution copy now carries both permissive licence texts.
  Third-party crates and the bundled typefaces keep their own licences.

### Upgrading

- No API or source change is required. Downstream distributions should replace their AGPL
  notice with the two new licence files and the updated `NOTICE`, and stop describing
  vn-core as copyleft.

## 0.5.9 — Draggable, resizable modals and version-only release files (2026-12-20)

### Changed

- **Modal frame** — the title bar now uses the page background (dark in dark mode and light in
  light mode) with a hairline underneath, and the title uses the native window title bar's
  12 px size (`DIALOG_TITLE`). The shared surface, close chip and body padding are unchanged.
- **Modal placement** — dragging the title bar moves the panel and the lower-right corner grip
  resizes it. Position and size are remembered per modal id in egui's temporary memory, and
  the panel is kept inside the window.
- **Bounded modal body** — the body scrolls vertically inside the panel and the panel is
  capped to the window, so long content never grows a dialog past the screen edge. `Size::fixed`
  opens at the requested height; `Size::window` still sizes to its content up to that edge.
- **Release files** — release titles and attached source zips now use the version alone:
  `0.5.9` and `0.5.9.zip`, with `0.5.9/` as the archive's top-level folder. Only the newest
  release keeps its attached zip; older releases lose theirs when a release is published.

## 0.5.8 — Audio quality, modular layout and capability fixes (2026-12-19)

### Changed

- **Audio and UI source layout** — the Audio page, reference-app audio state, worker, Helm
  exchange, `vn-audio` effects/graph/voice and `vn-ui` audio/widgets were split into focused
  modules with module-level documentation. The public paths are unchanged.
- **Audio: idle voices sleep** — the built-in voice chain now shares a per-voice activity flag.
  The voice signal raises it on a gate, the amplitude envelope lowers it when its release
  reaches silence, and the oscillator, filter, gain, channel strip, matrix, per-voice LFO and
  filter/modulation envelopes write silence without running their DSP while it is down.
  Parameter events are still absorbed, so a control changed before the next note is not lost.
  This cuts an idle 32-voice Synth graph from more than a full core to a small fraction of one
  and removes the constant callback starvation behind the clicks on development builds.
- **Audio: late-callback observation** — the output callback now compares consecutive host
  callback timestamps against the previous block's duration and counts noticeable gaps; the
  Analysis diagnostics show the count and the largest gap so a device starvation can be told
  apart from a controlled click.
- **Command bar right side** — the selects use the mockup's 4 px corners and thin line chevron,
  the ARP selects keep the 8 px text and 20 px boxes, the power switch is the compact uppercase
  ON/OFF control, the Volume/BPM pair carries the mockup's wider master strip and rules, and
  Info/theme use the 27 px top actions. The theme action shows the mockup's selected accent
  tile while the light theme is active, and the device line says `open`/`closed` while the
  popover keeps the detailed `sounding`/`silent` state.
- **Audio output opens on the first visit** — the Audio page makes one automatic attempt to
  open the default output when it is first shown; a failed attempt leaves it offline without
  retrying, and the explicit Open/Restart and Close controls remain in the device popover.
- **Development audio builds** — `vn-audio` and `vn-audio-io` are compiled at opt-level 3 in
  the dev profile (still 0 in the CI profile), so `cargo run` keeps up with the Synth graph.

### Added

- **Signal test bench and WAV export** — the Info panel can reopen the existing Signal & mixer
  test bench and the Analysis view, each with a route back to Synth. It can also render a known
  440 Hz reference tone or the current Synth patch offline (48 kHz / 24-bit stereo) and write a
  WAV to downloads (or the data folder), so a vn-core render can be compared with the same
  patch or tone played in Helm. The patch export holds C4 for 1.5 s with a 2 s tail; the test
  tone is two seconds of 440 Hz with short edge fades and uses the same engine block path.
- **Signal-quality and Helm fixture tests** — `crates/vn-audio/tests/quality.rs` guards the
  sine residual, the band-limited waveform non-harmonic floor and steady DC; the Helm fixture
  tests now cover oscillator H1–H10 profiles, sub/noise levels, distortion, delay, LFO/step
  modulation and the amp-envelope-to-cutoff centroid windows. The quality baseline and the
  remaining saw/square alias gap are recorded in `docs/AUDIO-HELM.md`.

### Fixed

- **Tasks job controls** — Cancel now reaches the worker that owns the running job's cancel
  flag, Clear finished removes completed rows from the task list, and the status bar reports
  the real running count. The reference app no longer constructs the unused `vn-shell` job
  board; its worker job list is the single source of truth.
- **Capability builds** — a build with the assistant (`net`) but without the document
  capability (`doc`) no longer advertises or dispatches the bibliography tool, which needs
  the document parser. The worker and tool imports now follow the feature that uses them:
  every application and `vn-ui` feature combination compiles and passes clippy with warnings
  denied.

## 0.5.7 — Helm parity and the Signal Deck command bar (2026-12-18)

### Changed

- **E1 envelope law** — `Envelope` decay and release are exponential with Helm's
  `1/256` per stated time (`(1/256)^(1/samples)`); attack remains linear. A 200 ms decay /
  150 ms release now matches the Helm fixture (decay-to-+1 dB 71.0 ms, release-to-−40 dB
  125.0 ms).
- **E2 filter response** — the 24 dB low/high/band responses use Helm's square-root-resonance
  two-stage state-variable chain with the inter-stage soft clip; the LP24/HP24 fixture now
  matches Helm within 0.1 dB through H10.
- **E3 reverb** — wet input uses Helm's `0.015` gain (`REVERB_INPUT_GAIN`) and the dry/wet
  control is an equal-power crossfade.
- **E4 formant** — Helm's MIDI/decibel vowel tables, gained band-pass bands and total vowel
  output gain replace the earlier linear-gain table; the fixture matches Helm's peak, RMS
  and partial shape.
- **E5 unison and master clip** — unison uses Helm's `1 / sqrt(floor(voices / 2) + 1)` gain
  table, and the voice graph ends in a `HardClip` at Helm's ±2.1 ceiling (`MASTER_CLIP_LIMIT`).
  `VoiceBuilder` enables the clip by default; `with_output_clip(false)` disables it. The
  oscillator stack keeps only a wide finite safety clamp.
- **E6 decision** — single-voice band-limited peak normalisation stays vn-core's own; Helm's
  fixed-point Gibbs peaks (1.17–1.19) are not copied. RMS and partials remain the guard.
- **E7 stutter** — the stutter follows Helm's capture/loop clock and cosine window, including
  the capture pass.
- **E9 polyphonic steal-legato** — `VoiceMode::Legato` now uses the polyphonic allocator and
  keeps envelopes and the per-voice LFO when a held voice is reused or stolen. `VoiceAssignment`
  carries the new `legato: bool` field; `VoiceAtlas::note_on` skips the per-voice LFO reset
  for a legato assignment.
- **E10 aftertouch fallback** — a note-on starts the voice signal's aftertouch at the pressed
  velocity (Helm's fallback); a later aftertouch event overrides it.

### Added

- **E8 audio-rate arpeggiator** — `ArpeggiatorNode` owns the sample-rate step clock, its own
  voice allocator and the note/expression events it generates for the standard voice nodes;
  `Processor::drain_generated_events` / `GeneratedEvents` deliver those events to later nodes
  in the same block. `ArpeggiatorNode` parameters are exported as `ARP_*`; `ArpReadback`
  publishes the active count and current note. The reference application builds the node
  (`VoiceBuilder::with_arpeggiator`), sends held-note changes and control targets only, and no
  longer clocks arpeggiator notes on the page.
- **Helm fixture guards** — `crates/vn-audio/tests/helm.rs` measures the E1–E7 engine fixtures
  against the recorded Helm values; the no-allocation test drives the arpeggiator node in a
  block.
- **Helm UI/interaction parity U1–U5** — `ParameterCycler` makes oscillator, sub and LFO
  waveform selectors cycle on primary/secondary click; the filter card has a top-left power
  button (`AudioUi::toggle_filter_power`); modulatable controls carry route badges, a
  right-click connect/disconnect/remove-all menu, drag-to-adjust modulation and double-click
  removal (`ModulationMenu`, `ModulationMenuAction`, `take_modulation_menu_actions`); the Info
  panel adds Animate Graphics and window-size presets plus the audio/MIDI settings; and the
  patch browser has Banks, Folders, Patches and Patch info columns (`PatchEntry`, `PatchBank`,
  `patches::catalogue`). The update check in the Info panel stays disabled under X2 so `vn-net`
  remains separate.
- **Helm interface parity H1–H14** — the Audio page now separates Distortion/Delay/Reverb/
  Formant/Stutter into five inline cards with header power toggles, splits the three LFOs into
  `MONO LFO 1`/`MONO LFO 2`/`POLY LFO` cards, and moves the board to the Keyboard Mod card with
  a More sources drawer. Envelopes use A/D/S/R bars beside the graph, the oscillators share one
  display with MOD between the shapes, and every module header carries a power mark
  (always-on modules fixed on, bypassable ones clickable). The instrument bar holds the patch
  viewer, output level bar and scope, device status popover, Volume/BPM and ARP strip; the
  matrix and Voice · Analysis move to Board/Routes/Voice secondary views; the footer splits
  2/6 voice, 3/6 keyboard, 1/6 Portamento; and the patch browser is window-sized.
  `Chrome::set_focus_mode` hides the shell rail/top bar for Synth focus mode, and the optional
  neutral grey Helm skin is local to the Audio page.
- **Signal Deck visual pass** — the Audio page now follows the latest Signal Deck mockup much
  more closely: 8 px cards with 28 px headers, semibold Inter titles and uppercase knob labels,
  compact units, marker-dot knobs, bordered graph panels, tighter oscillator/filter/effect
  rows, 62 px envelope graphs with compact amber A/D/S/R rows, 28 px LFO/step graphs, a 50 px
  keyboard, and formant bands whose three knobs sit on one line. The instrument bar always
  shows the vn-core / Audio · Synth brand block and the restored patch-initial mark and carries
  Info and theme. The eye button was removed;
  focus mode is toggled from the Info panel. The board footnote and the keyboard card's inline
  MIDI/MPE diagnostics were removed, and the diagnostics moved to the Info panel. MIDI inputs
  and the MIDI/MPE hex and hardware capture remain reachable through Info.
- **Signal Deck command-bar pass** — the instrument bar now keeps the mockup's 76 px one-band
  shape at the reference window's roughly 1,100 px of content (one row from about 1,068 px,
  two rows below, stacked under 760 px). The brand tile sits beside its two text lines with
  the mockup's divider; the patch block holds the name, meta and Browse/Save only, with
  Export .helm kept in the patch browser's Helm exchange row and Init patch moved to the
  browser's search row. The output monitor is a nested card with the mockup's bare scope,
  per-channel bars and true L/R peak readings, and a LIVE/OFFLINE state; the device status is
  a flat popover with a state dot; BPM no longer repeats its own label; and the ARP strip uses
  compact selects with draggable Gate/Octaves/Free readouts on two short lines.
  `ScopeView::bare` draws the trace without its own graph card and paints a centre line when
  there are no samples.
- **Signal Deck implementation** — the Synth page now follows `docs/mockups/audio-signal-deck.html`
  with its dark and light captures. The shell rail stays visible by default so the other pages
  remain reachable; Focus mode is optional, off by default, and does not change the brand block
  because the instrument bar now always shows it. The instrument bar carries Info and theme; a
  signal rail focuses OSC/MIX/FILTER/AMP/FX/OUT and holds the Board/Routes/Voice views and the
  selected-source chip; Feedback moved under the left oscillator group; the Modulation monitor
  lists the selected source's routes with signed depth bars; and focused cards carry the accent
  ring. The full engine control set remains, so the board scrolls where the single-screen
  concept is more compact. The Keyboard card adds C4 octave arrows and a moving four-octave range
  label. The design reference's earlier `audio-helm`, `audio-a2`, `audio-meter`, `audio-mixer`
  and `audio-studio` mockups were retired.
- **C1–C3 MIDI controls** — right-clicking any target-bearing control offers **Learn MIDI
  Assignment**; the next CC binds to that target, replaces an older binding to the same
  controller or target, and sets the target through its parameter descriptor (session-only
  bindings). The MIDI selector is multi-select, the worker opens every selected input through
  `midir` and merges their bytes into one parser, and it re-enumerates every two seconds to
  reopen selected inputs that return and drop those that disappear. The page keeps a missing
  selection visible for reconnect. Tests cover bindings, target families, multi-input UI and
  hot-plug retention; a physical MIDI capture remains V1.
- **P1–P4 Helm exchange and patch metadata** — the new application host module
  `host/helm.rs` reads and writes `.helm` documents and `.helmbank` ZIP archives, converts the
  common control set, maps Helm modulation amounts to this engine's normalized route depths, and
  keeps the conversion control-side. The patch browser gains a **Helm exchange** row, user patches
  store a folder (shown in the browser and exported as `folder_name`), and author/licence/folder
  are editable in Patch info. The mini patch block adds **Export**; `.helmbank` import merges
  atomically into the user bank. Conversion omissions and range clamps are recorded in
  `AUDIO-HELM-GAPS.md`. This is a best-effort control-set exchange, not a bit-for-bit clone, and
  no Helm asset is committed.
- **Voice-mode round-trip** — `SynthPatch` now stores the allocator mode (`voice_mode`), so a
  legato or mono patch saved to the bank keeps that mode; Helm's `legato`/`polyphony` fields map
  to it. `PatchEntry` carries the user folder.
- **Docs** — `AUDIO-HELM-GAPS.md` marks E1–E10, U1–U5, C1–C3 and P1–P4 resolved, records the E6
  decision and lists the Helm exchange limits; `AUDIO-HELM-PARITY.md` and `AUDIO-UI-PLAN.md`
  record that H1–H14 are delivered;
  `AUDIO-HELM-PARITY.md`, `AUDIO-UI-PLAN.md` and `AUDIO-UI.md` describe the per-control
  modulation workflow, cyclers, power button, Info panel and four-column browser;
  `AUDIO-HELM.md` carries the new vn-core measurements; `AUDIO-SYNTH.md`, `AUDIO.md`,
  `AUDIO-ROUTING.md`, `ARCHITECTURE.md` and `PLAN.md` describe the audio-rate arpeggiator,
  the engine-generated events, the Signal Deck and the MIDI/Helm exchange layers; the remaining
  hardware and conversion limits are in `AUDIO-HELM-GAPS.md`.

### Upgrading

- A `VoiceAssignment` literal or pattern outside `vn-audio` must add `legato: bool` (or use
  `..`). `VoiceMode::Legato` is no longer a mono-only mode: with one voice of polyphony it is
  mono legato; with more it is polyphonic steal-legato.
- `VoiceGraph` has an `arpeggiator: Option<ArpReadback>` field and `VoiceAtlas` has
  `arpeggiator()`/`output_clip()` addresses. A graph built with the default `VoiceBuilder`
  now ends in the ±2.1 `HardClip`; disable it with `with_output_clip(false)`.
- Formant, reverb, envelope, stutter and unison no longer sound like the 0.5.6 build: they
  follow the Helm measurements recorded in `AUDIO-HELM.md`.
- `SynthPatch` adds `folder` and `voice_mode`; `PatchEntry` adds `folder`. A literal outside the
  reference application should use `..SynthPatch::default()` / the new fields. The reference
  application's `audio` feature now pulls the workspace `zip` crate for `.helmbank` files.

## 0.5.6 — Audio page hardening and single-tab Synth view (2026-12-17)

### Changed

- **Widget pass toward the mockup** — the audio widgets keep every control and interaction
  while adopting the mockup's presentation: the knob now has a conic ring over a dark radial
  dial and pointer, with a **second knob type** (`KnobTone::Amber` for modulation/amount
  controls) and the compact 25 px `Knob::small` size; the toggle is the mockup's 22 × 12
  accent/amber pill; selectors are compact (120 px) 2 px-radius fields; the effects rail is a
  row of toggle + uppercase name cells; the step bars and waveform/response views use the
  mockup's gradient and fill; the matrix has its Source/Destination/Amount header; modulation
  sources are 3-column buttons with a live level line; and the keyboard uses light white keys
  and dark black keys. All existing controls, gestures, descriptors, accessibility metadata
  and tests remain.
- **One Audio tab for now** — the Audio page offers only the Synth instrument. The older
  Signal & mixer and Analysis views remain in the code and their tests for a later tab, but
  they are not reachable from the page.
- **Real-window evidence** — the Synth page now has reference-width and narrow-width captures
  from the running application in `docs/screenshots/audio-synth-reference.png` and
  `docs/screenshots/audio-synth-narrow.png`, compared with the mockup in
  `docs/AUDIO-UI.md`.

### Documentation

- **Final document review for the hold** — the release state at the hold recorded 0.5.5 released and
  0.5.6 held on `dev` without a tag; the UI plan records U1.8 (Helm widget parity and
  responsive density) as planned and not started. The parity inventory now carries the
  development-plan position, the scaling/tight-width plan (including tighter knob margins
  before wrapping) and the pure-safe-Rust scope for the missing widgets. Stale release and
  control-margin statements in `PLAN.md`, `UI.md` and `AUDIO-UI.md` were corrected.

### Added

- **Panel info buttons and Helm-shaped panel structure** — every Synth panel keeps its controls
  and moves its explanatory paragraph into an **i** circle in the header (shown on hover and
  exposed as the accessible button label). The oscillator card now places the wave at left and
  the controls at right, Sub · Mixer places the sub controls at left and the mixer levels at
  right, and the LFO card is three side-by-side sub-cards.
- **Helm-style `LevelBar`** — the vertical linear-bar widget used for the four mixer levels,
  with click/drag, keyboard steps, a value tooltip and an accessible slider role.
- **Pointer feedback** — knobs and sliders use resize cursors, envelope handles distinguish
  horizontal-time from vertical-sustain drags, step bars resize vertically, and the XY pad uses
  a crosshair while hovering and a grabbing hand while dragging. Headless tests cover the
  envelope and step cursors.
- **Helm parity inventory** — `docs/AUDIO-HELM-PARITY.md` records the panel and widget status
  against the inspected Helm source, and names the remaining gaps (per-control modulation
  highlight and the full modulation manager).
- **U1.7 hardening** — a headless 100/125/150% scale guard (`vn_ui_test::draw_scaled`), an
  accessible-primary-controls test for the Synth page and a manual ignored headless draw-loop
  measurement test. The measured draw loop (2026-12-17 debug host) is 1.317 ms/frame at
  1360 × 4600 and 1.188 ms/frame at 700 × 7600; the page histories remain bounded at 96
  envelope/LFO samples and 128 waveform trace slots per voice. The mockup delta list and
  current limits are recorded in `AUDIO-UI.md`; the U1 acceptance checklist is complete.
- **U1.8 Helm widget parity** — `ModulationHighlight` paints the selected source's signed route
  depth behind every descriptor-bound destination control; selecting a source turns the matrix
  card into a page-based modulation manager with per-route `ModulationSlider` depth strips,
  add-destination and remove actions; `FormantTuner` is the dedicated four-band board beside the
  XY pad and response; `TextSlider` carries the unison counts. The destination overlay and
  matrix-row highlight remain as second views, and the full-window modal, exact Helm section
  split and copied skin are recorded deferrals.
- **U1.8 responsive density** — the knob reduces its top/side padding and label/value depth
  before stepping the dial down, never below the 24 px hit target; cards tighten padding below
  280 px; the oscillator controls column, mixer bars, LFO sub-cards and instrument-bar row clamp
  widths/gaps before wrapping or stacking; generic sliders no longer force a 120 px minimum.
  The Synth page is checked at 100/125/150/200% and at a tight width, and the reference/narrow
  captures in `docs/screenshots/` were refreshed.
- **U1.8 compact instrument surface follow-up** — the Audio screen is its own full-width
  surface: the shell page heading and one-tab strip are gone, replaced by one compact
  status/device bar above the instrument bar. The four-column mockup layout begins at 1,050 px
  of content width; card metadata truncates instead of overlapping the title; secondary
  oscillator, envelope, LFO and step controls live in **…** menus while primary controls stay
  visible; the matrix editor is behind **Edit routes**; the effects inspector opens on a rail
  click; and the extra modulation card uses the source buttons' own level lines. The oscillator
  unison is a narrow stacked `TextSlider`, the step editor shows active steps with numbers, and
  the capture pair was refreshed.
- **Audio interaction polish** — on Synth the instrument bar is the only top bar: its patch
  card carries the status chips and device actions, and the instrument surface scrolls below
  the fixed bar. Menu triggers (including `…` and Add destination)
  and combo hover/selection use the suite palette instead of neutral-grey egui surfaces, and
  the compact `…` button sizes itself to its glyph. Waveform, filter-response, envelope, LFO and
  scope views no longer paint grids or centre lines over their curves. The ADSR editor now
  captures its graph scale at drag start and applies per-frame deltas, with the release handle
  at the end of the sustain plateau; Shift makes the drag finer. Headless tests cover the new
  release drag.
- **Audio spacing pass** — cards restore the mockup's wider inset and inter-card gap; OSC 2
  ratio moves to the oscillator menu and Shelf gain/DC blocker to the filter menu, shortening
  the oscillator and filter cards; the filter selectors sit below the knobs; LFO sub-card
  headers shrink to fit the four-column grid; and the Edit routes helper truncates instead of
  widening the matrix card. The narrow-layout tests now cover the zero-overflow result.
- **Audio Helm board** — the actual Helm six-column module board replaces the equal four-column
  layout above 1,050 px of content width. The top band has oscillators above split Sub/Mixer,
  feedback above filter with the modulation matrix, and effects above extra modulation and the
  arpeggiator; the three envelopes are wide panels with graphs beside 2x2 A/D/S/R clusters; the
  LFO and step cards share the next row; and the footer is voice controls at 2/6 width beside a
  4/6 keyboard. The older responsive grid remains below that width.
- **Audio control polish** — the four ADSR handles now show a grab hand and a closed hand while
  dragging (with a larger hit radius), waveform/filter/LFO previews paint only their curves with
  no filled shadow or filter cutoff guide, and the dark knob rings, slider rails, mixer bars and
  matrix depth strips use palette borders so they stay legible in the light theme. Compact `…`
  triggers keep a 24 px hit width; scroll bars are solid 12 px, 2 px-radius theme rectangles
  with a 36 px minimum handle for both axes. Headless tests cover the cursor, the curve-only
  shapes, the light-theme render, the sized menu trigger and the scrollbar style.
- **Audio interaction pass** — the Arpeggiator card is compact (pattern and On switch share a
  row; the duplicate label and tempo caption are gone); the synth keyboard routes clicks to the
  Synth graph and is covered by a page test that clicks C3 and checks MIDI note 48, with an
  output-closed hint when the stream is silent; all app modals use the shared compact header
  (14 px title, 16 px close chip, half-height vertical padding) and the patch browser is now that
  modal rather than an egui window.
- **Synth output target reserve** — the audio target table now reserves 4,096 slots instead of
  256, so installing the 32-voice Synth graph after the small starter graph no longer fails
  with `TargetTableFull`; this is the path that makes clicked keys sound on the Synth graph.
  Added a target-table replacement test with more than 256 parameters.
- **Docs prune** — the Helm UI plan and parity inventory now keep only the remaining interface
  gaps (H1–H14); the completed U1 phase history and old mockup checklist were removed from
  those living documents and remain in git history/changelog.
- **Helm port gap register** — new `docs/AUDIO-HELM-GAPS.md` lists
  every missing or differing Helm feature for next versions: measured DSP deltas (envelope law,
  filter high-frequency response, reverb gain, formant gain/partials, unison normalisation,
  oscillator peaks, stutter), audio-rate arpeggiation, polyphonic steal-legato, aftertouch
  fallback, MIDI Learn, multiple MIDI inputs, keyboard range shifting, Helm patch/bank
  compatibility and metadata, the remaining UI interactions, host/plugin gaps and verification
  gaps. The Helm UI plan, parity table, engine pages and README point to it.
- **Factory bank audibility check** — every one of the 24 factory presets is now checked for a
  velocity-to-amplitude route and a buildable Synth graph; the keyboard widget test also covers
  a press, a drag to another key and the release, each emitting the MIDI-style NoteOff/NoteOn
  pair.

## 0.5.5 — Audio UI widget foundation and Synth parity slices (U1.1–U1.6) (2026-12-17)

### Added

- **Parameter-bound knob** — `vn_ui::audio::Knob::from_descriptor` takes its label, range,
  unit, decimal places, logarithmic scale and double-click default from a
  `ParameterDescriptor`, so a page cannot drift from the engine's declared parameter. The
  reference application's parameter-knob helper now uses it. The knob also shows a hover
  tooltip and offers a right-click "Reset to default" item.
- **Headless input events** — `vn_ui_test::step_events` runs one frame with caller-supplied
  pointer, keyboard and modifier events against a persistent context. The new knob descriptor
  and right-click tests use it, making drag, click and menu interaction testable without a
  window.
- **Parameter-bound selector, slider and switch** — `ParameterSelector`, `ParameterSlider`
  and `ParameterSwitch` take their label, choices, range, unit, precision, scale and pan
  presentation from `ParameterDescriptor`. The reference application's parameter helpers
  use them, and its pan slider now lives in `vn-ui` rather than the page.
- **Accessible audio views** — the wave, filter-response, envelope, LFO, scope, step,
  voice-meter and keyboard views, the envelope and step editors and the parameter selector
  report an accessible role and label. `vn_ui_test` enables AccessKit and exposes the
  captured role/label pairs as `Drawn::accessible`; a headless test covers the audio set.
- **Interaction hardening** — Shift-fine drag, right-click default reset on sliders,
  selector keyboard cycling, explicit enabled/disabled states and shared descriptor-driven
  value text are covered by headless tests. `vn_ui_test::step_events_with_modifiers` carries
  a held Shift state for the fine-drag test.
- **Synth shell and top bar (U1.2)** — the Synth tab opens with the mockup's instrument bar:
  patch mark, name and bank meta, Browse and Save, output scope and peak, Volume/BPM/Voices
  knobs and the ARP switch. Browse opens a patch-browser popover. The instrument cards sit in
  the mockup's four-column grouping at the reference width, collapse to two columns at 1,180
  px and one at 760 px, and use compact `synth_card` frames. Voice · Analysis moved to a
  collapsible strip below the grid; the Audio page's tabs and header remain, and device
  actions stay below the bar. Headless tests cover the column order, reference/narrow/small
  widths and the patch-browser popover.
- **Instrument cards (U1.3)** — the oscillator stack is split into Oscillators, Sub · Mixer and
  Feedback cards; the filter card exposes the 1-pole/biquad form with the response curve; and
  the five effects are a compact rail with bypass switches plus an inspector for the selected
  node. The arpeggiator card moved below the keyboard row, and the fixed four-column order now
  follows the mockup (oscillators/sub/mixer/amplitude envelope; feedback/filter/envelopes; LFOs/
  step/matrix; effects). Tests cover the split cards, filter form and effects inspector
  selection.
- **Modulation interaction (U1.4)** — the source buttons and live block-rate meters moved into
  the mockup's Extra modulation card; selecting a source highlights its matrix rows. Every
  route row gained a ⋮ menu that removes all routes to the same destination, alongside the
  per-row Remove and Add route flow. Depth edits stay live and structural route edits still
  install at the block boundary; destination overlays remain with F1.
- **Effects and patch workflow (U1.5)** — the effects inspector covers every node parameter and
  the patch browser gained a search field plus per-row Delete. Delete is a host action that
  rewrites the user bank atomically, refuses factory names and leaves a missing user patch
  reported in the page notice; saving under an edited name remains the Save As path. No UI
  code touches the patch-bank file.
- **F1/M1 parity features (U1.6)** — the Formant effect gained four per-band tune/resonance/
  level offsets with smoothed linear scales, a pure `formant_bands`/`formant_response_db`
  pair, an X/Y pad, a four-band tuner and a response view. `VoiceTraceReadback` publishes a
  bounded lock-free waveform ring per voice (128 points, every 8th sample); the Synth page
  draws it and the selected voice's poly-LFO history. The modulation matrix gained a
  destination Overlay showing every route to one target with signed bars. `MidiParser` now
  decodes typed RPN data entry (RPN 0 pitch-bend sensitivity, RPN 6 MPE Configuration) and
  the application applies one global bend range, per-zone MPE member counts and a separate
  timbre source (CC 74), with rows for the zone state, RPN range and hardware-capture state.
  The MIDI/MPE, formant and per-voice analysis limits are recorded in `AUDIO-SYNTH.md` and
  `AUDIO-UI.md`; no unsafe code, render-path allocation or Helm asset was added.

### Fixed

- **Voice-signal random state** — the timbre output channel added after the random channel
  no longer overwrites the retriggered random value with the stale starting value. The
  random source now holds its value across later output channels as the gate-rise contract
  requires.

## 0.5.4 — modulation routing R3/R4: shared targets, amplitude-envelope source and Helm reference (2026-12-17)

### Added

- **Helm reference evidence (R4b)** — `docs/AUDIO-HELM.md` records the
  out-of-tree Helm fixture set (pinned commit `abdedd527e6e1cf86636f0f1e8a3e75b06ed166a`), the
  18 fixture definitions, measured peak/RMS, harmonic and filter-curve tables, envelope and
  modulation timings, effect comparisons and the documented tolerances. The measurements record
  the expected oscillator/envelope-law differences, the unison normalisation difference, the
  filter's high-frequency divergence, the reverb input-gain difference (`0.25` versus Helm's
  `0.015`) and the formant gain/partial differences. No Helm source, patch, skin or GPL asset is
  committed and no CI job requires Helm.
- **Routed-synth benchmark** — `crates/vn-audio/benches/render.rs` gains an eight-voice routed
  synth row covering the shared and voice matrices, shared LFOs, step sequencer, amplitude
  envelope source and effects chain. The measured 2026-12-17 baseline is recorded in
  `docs/AUDIO-CONFORMANCE.md`.

- **Amplitude-envelope source (R4a)** — `ModulationSource::AmplitudeEnvelope` is the fifteenth
  source, key `amp_envelope`, kind poly. The routed template builds the amplitude envelope as a
  control-level `Envelope::new(1)` generator fed a DC signal before the matrix, and applies its
  `0..=1` level to the voice audio through a linear `Gain` after the oscillator. The envelope
  can therefore drive oscillator and filter targets without closing a cycle against the
  oscillator. The fixed `build()` template keeps its audio-multiplying envelope, and the routed
  legacy route set still matches it sample for sample.
- **Control-level envelope readback** — `Envelope` now publishes the shaped envelope level
  instead of the audio sample multiplied by the level. For the filter and modulation envelopes
  (fed DC) the value is unchanged; the amplitude-envelope meter and per-voice analysis trace now
  read the `0..=1` control value.
- **Amplitude-envelope cycle rule** — amplitude-envelope time targets now own the amplitude
  envelope as their source, so a route list that uses `amp_envelope` as a source and also
  targets `amp_attack/decay/sustain/release/delay/hold/curve` is refused with `EnvelopeCycle`.
  The Synth page's existing Amp env chip is a live route source and its help text says so.

- **Shared modulation matrix** — a `ModulationMatrix` for shared targets, bounded at
  `MAX_SHARED_MODULATION_ROWS = 16` rows and wired only to the mono sources its route list
  uses. It carries the stable shared target order: the four shared LFO controls, master gain
  and the thirteen effect controls. The voice matrix keeps its 32-row bound.
- **Shared performance source** — a `SharedPerformance` node supplies the mono mod-wheel and
  raw pitch-wheel values to the shared matrix; the per-voice `VoiceSignal` channels remain for
  voice targets.
- **Shared LFO and master gain targets** — routing `mono_lfo_1/2_frequency` or
  `mono_lfo_1/2_amplitude` creates the targeted shared LFO after the shared matrix and wires
  only the enabled inputs. A shared LFO that is both a shared-matrix source and a shared
  target is refused as a cycle. Routing `master_gain` adds a modulation input to the mixer.
- **Effect modulation targets** — `Distortion`, `Delay`, `Reverb`, `Formant` and `Stutter`
  gain optional modulation inputs for drive/mix, time/feedback/mix, damping/feedback/mix,
  formant X/Y and stutter rate/resample/softness, appended after the audio channels in a
  stable per-node order and enabled only when a route names them. Each input adds a declared
  full-scale range before the parameter's safety clamp. The routed builder wires the shared
  matrix outputs to those inputs when the effect chain exists; validation refuses the targets
  when it does not.
- **Route editor and tests** — the Synth page offers shared targets only from the five mono
  sources and labels each target's full-scale depth. Tests cover the per-node input order, a
  non-zero response for every effect target, shared route capacity and cycles, the routed
  builder's effect input counts, the editor's mono-source filtering and an allocation-free
  routed render that includes the effect targets. The routing contract and work order are
  updated in `docs/AUDIO-ROUTING.md`.

### Upgrading

- `ModulationTarget` gained thirteen effect variants (`DistortionDrive` through
  `StutterSoftness`) and `ModulationTarget::ALL` and `SHARED_TARGETS` changed length; a
  downstream exhaustive match needs the new arms. `RouteFeatures` gained the public `effects`
  field, so a struct literal must name it.
- `ModulationSource` gained `AmplitudeEnvelope`; a downstream exhaustive match needs the new
  arm. The key is `amp_envelope`, the kind is poly and the source is available in every voice
  template.
- `VoiceNodes::envelope` in a routed voice now names the amplitude-envelope level generator
  (the same key, gate and parameter events, and its readback is the level). A custom caller
  that connected voice audio through that node should use the routed builder instead.
- `Envelope::with_readback` publishes the shaped control level; a caller that read the audio
  output through the readback sees the level now. The amplitude-envelope `EnvelopeCycle` now
  names `ModulationSource::AmplitudeEnvelope` for amplitude-envelope time targets.

## 0.5.3 — Audio revision, original presets and modulation routing R1/R2 (2026-12-16)

### Added

- **Original factory preset bank** — `presets/factory.json` defines 24 original vn-core
  Synth patches covering pads, leads, basses, plucks, keys, formant, stutter, sequence and
  arpeggio material. The reference application embeds the bank at build time and merges it
  with the user's local bank in the patch browser; a saved patch with the same name shadows the
  factory version, and the factory bank is never written to disk. The preset examples are
  original work under the repository licence: the third-party Helm preset seed collection, its
  attribution and its CC-BY notice entry are removed.
- **Keyboard Hold latch and the 50/50 bottom row** — the Synth page's bottom row now splits
  equally between Voice · Dynamics (left) and the keyboard (right), and the keyboard toolbar
  gains a Hold switch that shares the sustain state: releasing a key while Hold is on keeps
  that note sounding until the latch is cleared. The mockup places the same Hold button in
  the keyboard toolbar, and its oscillator rows now use a narrower, taller wave viewer with
  the four knobs in a 2×2 block. Stale "matrix row 16"/"sixteen-row" references were corrected
  to matrix row 19 and nineteen rows.
- **Synth mockup refresh** — the former `audio-helm` mockup (now retired) was a four-column
  instrument reference with a neutral iron palette, a factory patch header, the extra modulation
  source buttons, LFO/step/matrix columns, a vertical effects rail and the keyboard. The header
  named the original factory preset, and its PNG was regenerated.
- **Helm modulation sources** — `VoiceSignal` gains mod-wheel, raw pitch-wheel and per-voice
  random channels. `ModulationReadback` gains slots for all three (source count 15), the default
  synth template grows to 19 matrix rows with the raw pitch wheel, mod wheel and random routed
  into cutoff, and the reference application sends the raw pitch wheel with the performance
  bend, routes CC1 to the mod wheel, adds a mod-wheel control, expands the source chips and
  meters, and covers the new sources in engine and UI tests.
- **Live modulation routing plan** — `docs/AUDIO-ROUTING.md` proposes the route contract, the
  voice and shared matrix split, the source/target inventories, the version-3 patch migration,
  the phased engine work and the mockup-parity checklist. It records the agreed boundaries:
  no `.helm` patch import, no plugin hosting, Helm only as an out-of-tree measurement
  reference, and routing/targets before formant, per-voice traces and the full UI pass. The
  planning pass also compiled the pinned Helm engine out-of-tree and rendered a reference WAV;
  the harness stays outside the repository and no Helm source or patch is committed.
- **Modulation routing R1** — the engine gains a source/target catalogue, typed route
  validation (unknown keys, availability, duplicates, the 32-row voice bound, finite depth,
  source/target kind and envelope cycles), and `VoiceBuilder::build_routed`: a route-aware
  voice matrix whose rows are the patch's route list, with source inputs and envelope-time
  targets wired from that list. The existing fixed 19-row `build()` template is unchanged and
  the routed template matches it sample for sample for the legacy route set and its nonzero
  subset. The shared matrix remains R3; R1 records its target kind and the 16-row bound.
  `SynthPatch` is version 3 and stores `routes: [{source,target,depth}]`; version-2 documents
  are migrated through the legacy table with zero-depth rows dropped, and the 24 factory
  patches are rewritten as version 3. The Synth matrix card is a route editor with source and
  target dropdowns, signed depth, add/remove and a 32-row bound; depth edits stay live and a
  changed route shape prepares and installs a new plan at a block boundary; the route row
  shows the target's full-scale value and a running graph reports when notes were released.
  R1's targets were the existing gain, cutoff and envelope-time targets; R2 adds the
  oscillator, filter and per-voice LFO targets, while shared targets and the amplitude envelope
  as a source remain the later slices in `docs/AUDIO-ROUTING.md`.
- **Modulation routing R2** — the voice target catalogue grows from 23 to 47 targets:
  oscillator pitch (transpose/tune/feedback), oscillator 1/2, sub and noise levels, cross
  modulation, feedback amount transpose/tune, saturation, pulse width, sub shuffle and unison
  detune (17); filter resonance, blend, drive, keytrack amount and envelope depth (5); and
  per-voice LFO rate and depth (2). `OscStack`, `Filter` and `Lfo` gain flag-selected,
  ordered modulation inputs, and the route-aware builder enables and wires exactly the inputs
  a route list names; the oscillator and a targeted per-voice LFO are created after the matrix
  so routed modulation cannot form a cycle. Validation now also refuses the per-voice LFO as
  both a route source and a rate/depth target. Each target has a direct node test at a nonzero
  modulation value, plus input-order, catalogue round-trip and builder input-count tests; the
  routed allocation guard runs R2 oscillator, filter and LFO targets. The route editor exposes
  the new keys and their unit/full-scale labels. Shared targets, the shared matrix and the
  amplitude envelope as a source remain R3/R4.

### Changed

- **Audio documentation brought to the current implementation.** The README's guarantee list
  moves to `docs/ARCHITECTURE.md` §9 and the README keeps its test inventory. `AUDIO.md`,
  `AUDIO-CONTROL.md`, `AUDIO-SYNTH.md`, `AUDIO-UI.md`, `AUDIO-CONFORMANCE.md` and
  `AUDIO-DEVICE-PROTOCOL.md` now describe what exists, including the current limits. Obsolete
  planning and review notes (`AUDIO-A2`, `AUDIO-A3`, `AUDIO-A4`, `AUDIO-PLATFORM`,
  `AUDIO-HELM`, `AUDIO-REVIEW`) are removed from the repository and from the README index.
- **README test counts.** The test badge, category table and `docs/TESTS.md` counts were
  updated after the factory-bank and UI test additions.
- **Routing R1 documentation.** The README index, `AUDIO.md`, `AUDIO-SYNTH.md`, `AUDIO-UI.md`,
  `AUDIO-CONFORMANCE.md`, `ARCHITECTURE.md`, `PLAN.md`, `UI.md`, `presets/README.md` and the
  test inventory now describe the route-aware engine, version-3 routes, migration, the
  24-patch factory bank and the route editor, and keep R2–R4/F1/M1/U1 as open slices.
- **Routing R2 documentation.** The README test inventory, `AUDIO-ROUTING.md`,
  `AUDIO-SYNTH.md`, `AUDIO-UI.md`, `AUDIO.md`, `AUDIO-CONFORMANCE.md`, `ARCHITECTURE.md`,
  `PLAN.md` and `TESTS.md` now describe the R2 target catalogue, the per-node modulation
  inputs, the poly-LFO cycle rule and the new tests, and keep R3/R4/F1/M1/U1 open.

## 0.5.2 — Helm-style synth parity: modulation, pattern, voice policy and tempo sync (2026-12-16)

### Added

- **Voice policy and tempo sync parity** — `VoiceAllocator` gains a live 1–32 polyphony limit
  (the table keeps its capacity), a `PortamentoType` (Off/Auto/On) and a pure
  `tracked_velocity` helper. `StepSequencer` gains a reset trigger and wider BPM/steps-per-beat
  ranges for dotted and triplet divisions, and `vn-audio` gains a pure `tempo` module with
  Helm's twelve synced divisions and the Seconds/Tempo/Dotted/Triplets mapping. The reference
  application prepares 32 voices, defaults to 16, and adds Polyphony, Vel track and Porta type to
  Voice · Dynamics. Each LFO, the step sequencer, arpeggiator, delay time, stutter repeat and
  stutter resample choose free or synced timing; the shared LFOs, step sequencer and arpeggiator
  also choose Free, Retrigger or Sync to playhead, with reset events scheduled from the control
  side. `SynthPatch` is version 2 and carries the new controls (older documents load with their
  defaults). The **Voice policy** and **Tempo sync** rows in `docs/AUDIO-HELM.md` are now
  **(DONE)** and the dated gap audit records the closures.
- **Per-voice analysis, panel revision and Helm gap audit** — `ModulationReadback` gains an
  analysis-only amplitude-envelope slot (`MODULATION_SOURCE_AMPLITUDE_ENVELOPE`, source count
  12), and `SimpleVoice` publishes the amplitude envelope through the same lock-free table as
  the filter and modulation envelopes. The reference application gains a bounded control-side
  `VoiceEnvelopeHistory` and a Voice · Analysis card that selects one of the 32 prepared voices and
  draws its amplitude, filter and modulation envelope histories once per UI frame. The Synth
  page moves the keyboard into a narrower right-hand card beside a new Voice · Dynamics card
  (mode, portamento, velocity, aftertouch, bend, sustain, all-notes-off), and the knob view
  reserves eight logical pixels above its circle so knob rows stop touching the displays above
  them. The **Analysis** comparison row is **(DONE)** with a parity note, the Helm study gains
  a dated gap audit and a Voice policy/Tempo sync table, and plugin hosting (VST/AU/LV2/CLAP)
  is **deferred by product decision**. Section 11 of the Helm study inventories the work that
  remains after 0.5.2.
- **Time/pattern, presets and input parity** — `vn-audio` gains a tempo-synced `StepSequencer`
  node (32 signed steps, active-step count, BPM, steps/beat, smoothing, value and position
  readback) and a held-note `Arpeggiator` (up/down/up-down/as-played/random, up to four
  octaves, deterministic random). `VoiceBuilder::with_step_sequencer` adds the optional shared
  node after the effects and wires it to the last matrix row; the runtime has a new
  `MODULATION_SOURCE_STEP_SEQUENCER` readback slot. `VoiceSignal` gains a normalized
  pitch-bend channel and `PITCH_BEND` parameter, `VoiceAtlas::pitch_bend` turns semitones into
  events, and a `MidiParser`/`MidiMessage` pair decodes MIDI 1.0 notes, pressure, controllers,
  running status and 14-bit pitch bend while preserving channels. The reference application
  gains a versioned `SynthPatch` document and JSON bank under its data folder, a patch strip,
  a `StepSequencerEditor`, an arpeggiator card, pitch-bend wheel/range, a MIDI/MPE byte
  parser/router and a MIDI input selector. The app lists MIDI inputs and opens the selected
  port through `midir` 0.11.2 on its worker; the callback forwards raw bytes to the frame's
  parser and the audio callback never handles MIDI. The **Time/pattern**, **Presets** and
  **Input** comparison rows in `docs/AUDIO-HELM.md` are **(DONE)** with parity notes. A
  hardware MIDI capture is not part of the automated tests.
- **Modulation, feedback and effects parity** — the default Synth graph now carries sixteen
  matrix rows (velocity, shared and per-voice LFOs, filter/modulation envelopes, aftertouch,
  note and gate routes, and amplitude envelope-time targets). `ModulationReadback` publishes
  each source per voice through fixed atomic slots, and `VoiceBuilder::with_modulation_readback`
  returns the handle; `Lfo`, `Envelope` and `VoiceSignal` gained optional readback builders.
  `OscStack::FEEDBACK` is now the Helm-shaped one-period output loop with signed amount,
  `FEEDBACK_TRANSPOSE` and `FEEDBACK_TUNE`. `vn-audio` gains `Distortion`, `Delay`, `Reverb`,
  `Formant` and `Stutter` processors, a `VoiceBuilder::with_effects` master-tail chain and
  `VoiceAtlas::effects`. The Synth page wires all five effects, feedback transpose/tune,
  channel aftertouch, source-selection chips, row highlights and live source meters;
  `vn-ui::audio` gains `ModMeterView` and highlighted matrix rows. The **Modulation**,
  **Feedback** and **Effects** comparison rows in `docs/AUDIO-HELM.md` are **(DONE)** with
  parity notes.
- **H2 Filter, Envelopes and LFOs parity** — `Filter` gains a 12/24 dB low-band-high pass
  blend, low/band/high shelves, an explicit shelf gain, a dedicated -128..+128 semitone
  envelope depth with an audio-rate envelope input, and invertible keytrack; the response
  helper now takes blend and shelf gain through `filter_response_db_with`. `Envelope` gains
  seven audio-rate time inputs, and `VoiceBuilder` adds an optional per-voice modulation
  envelope, per-voice LFO and amplitude envelope-time targets; the default Synth graph uses
  two shared mono LFOs plus one per-voice LFO, three envelopes and a sixteen-row matrix. `Lfo`
  gains Helm's thirteen waveform codes, a reset parameter and deterministic smooth-random
  state. `vn-ui::audio` gains the draggable `EnvelopeEditor`. `EnvelopeView`, the filter
  response view and the Synth page show the expanded controls. The **Filter**,
  **Envelopes** and **LFOs** rows in `docs/AUDIO-HELM.md` are **(DONE)** with parity notes,
  and the review record, test inventory, README and audio design docs are reconciled with the
  delivered state.
- **H2 voice-parity slices** — `OscStack` gains a seeded white-noise source, a one/two-octave
  sub choice, two full oscillators with per-oscillator transpose/tune/unison/detune/harmonize
  and level controls, Helm's paired detune slots, bidirectional sine cross modulation, and an
  explicit primary level alongside the second, sub and noise levels. `Envelope` gains delay,
  hold and a curve parameter, and `VoiceBuilder` can add an optional per-voice filter envelope
  gated with the note and routed as the last matrix source. `Filter` gains 24 dB
  low/high/band answers, input drive and keyboard tracking with a note input; `VoiceBuilder`
  now offers up to three shared LFOs. A harmonic-profile test measures the sine, saw, square
  and triangle at 44.1, 48 and 96 kHz. The Synth page exposes all of these, including a
  matrix whose last row starts at depth zero (later slices grow it to sixteen rows). The
  **Oscillators**, **Sub** and
  **Mixer** rows in `docs/AUDIO-HELM.md` are marked **(DONE)** with parity notes (the mixer is
  integrated in `OscStack`, not a separate node). At that slice, filter shelves, per-voice
  readback, the full step/pyramid alias table and the remaining A7.5–A7.8 work stayed open; the
  modulation/feedback/effects bullet above closes readback and the effects chain.
- **Audio review record** — `docs/AUDIO-REVIEW.md` records the scope, verification, limits
  and Helm parity notes for the H1 wiring and H2 slices; `docs/AUDIO.md`,
  `docs/ARCHITECTURE.md`, `docs/MODULES.md` and `docs/AUDIO-CONFORMANCE.md` were reconciled
  with the current engine and page state.
- **H1 Synth surface over the real voice graph** — `VoiceBuilder` now adds up to
  `MAX_SHARED_LFOS` three shared LFOs and an optional master filter after the DC blocker, with
  one live cutoff row per LFO in the default voice template. `vn-ui::audio` gains the playable
  `KeyboardView` and its `KeyboardEvent`. The demo's Synth tab now owns a 16-voice prepared
  plan: the keyboard drives a real `VoiceAllocator` and `VoiceAtlas`, the three LFO nodes and
  the modulation matrix are live, and the oscillator, amplitude envelope and per-voice filter
  controls broadcast to every voice. Switching between Synth and Signal &
  mixer installs the matching prepared plan at a block boundary; the Analysis tab keeps the
  running graph.
- **H1 Synth tab and audio view widgets** — `vn-audio` gains pure, allocation-free preview
  helpers (`Waveform::preview`, `OscWaveform::preview`, `LfoWaveform::preview` and
  `filter_response_db`) for control-side drawings. `vn-ui` gains an `audio` feature with
  pure-Rust custom views: `Knob`, `WaveView`, `FilterResponseView`, `EnvelopeView`, `LfoView`,
  `ScopeView`, `StepSequencerView`, `ModMatrixView` and `VoiceMeter`; the existing
  `SpectrumChart` is reused. The demo Audio page opens on a new Helm-shaped Synth tab over the
  live graph: the two source voices, filter response and output-tap scope are wired, while at
  that H1 slice the LFO, step sequencer, modulation matrix and effects cards were labelled
  previews. The later modulation/feedback/effects bullet wires the LFO, matrix, meters and
  effects, and the Time/pattern bullet closes the step sequencer and arpeggiator. The Signal &
  mixer and Analysis tabs remain.
- **Mockup refinement** — the Helm-shaped Audio mockup now has consistent rectangular cards,
  tighter control rows and a compact five-cell effects rack. `docs/AUDIO-UI.md`,
  `docs/AUDIO-HELM.md`, `docs/PLAN.md` and the README describe the H1 slice.

### Upgrading

- `VoiceSignal` now carries five channels and five parameters: velocity, key, aftertouch, gate
  and normalized pitch bend. The default voice connects the fifth channel to its oscillator's
  frequency-modulation input, so the oscillator now has one frequency input in the default
  template. Custom voice templates that pass a `VoiceSignal` to a matrix are unaffected, but
  code that asserts the old four-channel or four-parameter count must follow
  `VOICE_SIGNAL_PARAMETERS`. `MODULATION_SOURCE_COUNT` grew to 12 for the step-sequencer and
  amplitude-envelope readback slots; use the constant rather than a literal. The amplitude slot
  is analysis-only and does not add a matrix row.
- `VoiceBuilder` gained `with_step_sequencer`; `VoiceGraph` gained `step_position` and the
  `VoiceKeySpace`/`VoiceAtlas` surface gained the optional step-sequencer key. Custom code that
  builds those structs literally should account for the new fields.
- The `vn-core-demo` `audio` feature now pulls `midir` 0.11.2 for the OS MIDI input adapter and
  the lockfile gains nine target-specific packages. `vn-audio`, `vn-audio-io` and the other
  engine/adapter crates keep no MIDI dependency.
- `OscStack::FEEDBACK` now means a signed one-period delayed output loop in `-100..=100`
  percent, not the previous phase-feedback amount. Use the new `FEEDBACK_TRANSPOSE` and
  `FEEDBACK_TUNE` parameters to move the loop pitch.
- `VoiceKeySpace` is now `Clone` rather than `Copy`, because it can carry the optional
  modulation readback handle. Custom voice templates should clone it when a copy is needed.
- `vn_ui::audio::ModMatrixRow` gained a `highlighted` field for source selection. Code that
  builds the struct literally must set it.

## 0.5.1 — lighter CI, source-zip releases, A7.4 shapes and the Helm-shaped Audio plan (2026-12-16)

### Added

- **Helm front-end study and Audio page proposal** — `docs/AUDIO-HELM.md`
  records what Helm's 992 × 734 editor is made of, what `vn-core` already has, the visualisation
  inventory, the pure-Rust custom widget plan and the H0–H5 path to Helm parity. The design
  reference was the former `audio-helm` mockup (now retired; the current reference is
  [`docs/mockups/audio-signal-deck.html`](docs/mockups/audio-signal-deck.html)): a top patch bar,
  three-column oscillator/filter/modulation/effects surface, keyboard and the existing
  Analysis tab. This was a proposal; no engine or page code was changed by it.
- **A7.4 oscillator shapes and sub shuffle** — `OscStack` now declares twelve periodic
  waveforms: the original sine, triangle, square, sawtooth, saw down and pulse, plus the Helm
  waveform families three/four/eight step and three/five/nine pyramid. The step shapes use
  per-edge PolyBLEP; the pyramids sum band-limited squares. Each waveform choice is available
  on the primary, second and sub oscillators. The sub oscillator also gains a **sub shuffle**
  parameter, a normalized two-segment phase warp (zero is the unmodified wave) with the local
  phase slope used for band-limiting. Tests cover the twelve-waveform bounded render, the step
  levels and the shuffle warp, and the allocation guard runs the shuffled sub path.

### Changed

- **A lighter CI and release** — the pull-request gate is one Ubuntu job (`cargo xtask ci`);
  the release is one Ubuntu job that attaches the tagged repository as
  `vn-core-<version>.zip` instead of a universal archive and checksum file, and it no longer
  runs the MSRV/API quality jobs or Windows/macOS gates. `quality.yml` and `deny.yml` are
  manual. `release-assets.yml` keeps only the newest release's source zip, so older releases
  keep their notes/tag and GitHub source archives but lose the attached zip. The release
  guidance in `docs/RELEASING.md`, `AGENTS.md` and the plan follows the same rule.

## 0.5.0 — audio A7 synthesizer core, English application and the mockup Audio screen (2026-12-16)

### Added

- **Optional lossless FLAC** — the new `flac` feature on `vn-audio-file` adds
  `FlacDecoder` / `FlacEncoder` for integer PCM 8/16/24/32-bit through `flac-codec`
  (MIT/Apache-2.0, `#![forbid(unsafe_code)]`), with streaming decode/encode, typed errors,
  file adapters, WAV/FLAC player-contract parity and an external `ffprobe`-checked example.
- **`vn-audio-session`** — a new MIT composition crate for file → optional rate adapter →
  engine → device playback. `FileFeeder` pumps bounded control-side work, `PlaybackSession`
  opens the `vn-audio-io` output path, and `SessionLatency` keeps declared engine/adapter
  latency separate from a measured device report. Offline tests cover direct and
  44.1→48 kHz feeding; no automation opens a real device.
- **Test inventory and gate coverage** — [`docs/TESTS.md`](docs/TESTS.md) adds a categorized
  view of the 1,365-test all-features suite and the improvement targets. The gate's
  all-features run now includes `vn-audio-file` and `vn-audio-session`, so the optional FLAC
  tests run in CI.
- **A7 synthesizer-core start** — `vn-audio` adds `poly::VoiceAllocator` with a fixed voice
  table, note on/off, same-note retrigger, released-before-held stealing, a sustain pedal,
  mono/legato modes, all-off, reset, clamped velocity, equal-temperament `note_to_hz` and a
  copyable `Portamento` glide; `Lfo`, an allocation-free generator node with sine, triangle,
  square, sawtooth and deterministic sample-and-hold waveforms, smoothed rate/depth/phase,
  waveform crossfading, stable parameters and a reset; and `OscStack`, a generator node with a
  15-voice unison bank (detune and stereo spread), a second oscillator with FM and hard sync,
  a half-frequency sub oscillator, feedback, saturation, pulse width, portamento and six
  band-limited periodic waveforms.
- **A7.3 modulation matrix and audio-rate targets** — `ModulationMatrix` is a bounded,
  allocation-free node with a fixed row table (source channel, target channel, depth and
  inversion) and clamped outputs; its 16 row depths are live parameter descriptors, signed so
  a negative depth inverts the row. `VoiceSignal` provides velocity, key, aftertouch and gate
  on four audio-rate channels. `OscStack` frequency, `Filter` cutoff/Q, `Gain` amplitude and
  `ChannelStrip` pan accept optional modulation inputs; `Gain` also offers a linear `0..=1`
  law. A direct event or target sets the base value; the matrix adds its contribution and the
  target applies its own bounded scale. Tests cover an LFO cutoff sweep, velocity/gain
  inversion, envelope/gain, Q modulation, pan modulation, a per-voice
  velocity→pitch/cutoff template and live row-depth edits.
- **A7.6 voice builder and note-event atlas** — `VoiceBuilder` builds one voice per slot from a
  `VoiceTemplate` (the default `SimpleVoice` is `VoiceSignal + velocity/shared-LFO
  ModulationMatrix + OscStack + Envelope + low-pass Filter + linear velocity Gain +
  ChannelStrip`), adds one shared `Lfo` before the voices, sums them through a shared `Mixer`
  and `DcBlocker`, and exposes stable `VoiceKeySpace` keys plus the per-voice
  matrix/filter/gain/strip keys. The default matrix's second row wires the shared LFO into the
  filter cutoff at depth `0`, ready for the live row-2 depth parameter. `VoiceAtlas` turns
  `VoiceAssignment`/`VoiceRelease` into fixed-size `VoiceEvents`: frequency and gate changes,
  same-frame gate-off/gate-on retrigger pairs, sustain-deferred releases, explicit `gate_off`
  and an `aftertouch` hook for the future MIDI/MPE source. Tests cover a 16-voice render, one
  voice matching the same voice in a two-voice graph, stable keys, velocity amplitude,
  retrigger/sustain event order and the plan-install retirement path.
- **No-allocation guard for the new graph** — the `no_alloc` test also runs a complete
  per-voice graph with `VoiceSignal`, `ModulationMatrix`, `OscStack`, `Envelope`, `Gain`,
  `Filter`, `ChannelStrip`, `Mixer` and `DcBlocker`.
  The Helm comparison, gaps and remaining A7.3–A7.8 plan are in
  `docs/AUDIO-SYNTH.md`; the open items inside the delivered A7.3/A7.6
  slices are listed there (live matrix source/target editing, envelope-time targets, a second
  LFO, master effects, aftertouch/MIDI input, presets and the host path).
- **Two-tab Audio page and live spectrum** — the Audio page now has the existing
  **Signal & mixer** tab and a compact **Analysis** tab. `vn-audio-analysis` (MIT) computes a
  fixed-window Hann spectrum over `rustfft` with preallocated scratch and no allocation in
  `push`; `vn-audio-io` adds the bounded `Output::start_with_tap` / `OutputTapHandle` SPSC tap
  whose callback only copies engine output; `vn-ui` adds `chart::SpectrumChart`; and the demo
  drains the tap on the control side, analyzes both channels and offers L/R selection,
  512–4096-frame Hann windows and 0/50/75/90% power smoothing. `docs/AUDIO-UI.md`
  and the former (now retired) `audio-studio` mockup were updated with the implementation status
  and renders. No hardware measurement is claimed, and the spectrum still does not enter
  `Engine::process`.

### Changed

- **`VoiceAssignment::retrigger` is explicit for reused and stolen voices** — the allocator now
  reports `retrigger: true` whenever a released or held voice is reused for a new note in poly
  mode, as well as for a same-note retrigger; `VoiceMode::Legato` stays `false`. `VoiceAtlas`
  uses that flag to emit a gate-off/gate-on pair at one frame. A caller that ignores the flag
  will not restart an already-open envelope on a stolen voice.
- **Audio page matches the mockup** — the Audio page now uses the mockup's two-line tab
  kickers and raised active tab, the voice/level columns, and the analysis session, latency,
  spectrum-path and honesty cards. The engine facts in **Audio engine** are one-line rows
  (device, rate/block, declared latency, graph or drops) inside a compact card, with the
  supporting sentence on hover instead of a second text line. The page header carries the live
  rate, channel layout, buffer and stream state; the spectrum controls
  are compact inline dropdowns; the chart labels stay inside the plot and the peak marker
  carries its label; and the type across both tabs is smaller. No hardware measurement is
  claimed. The test inventory is now 1,365 all-features (1,361 default), and the shipped
  window's dark-theme captures are in [`docs/screenshots/`](docs/screenshots/).
- **The demo application speaks English** — the reference application's screens, labels,
  subtitles, notices, help copy, errors, tool descriptions and log lines are English; the
  shared `vn-audio` parameter labels, `vn-doc` template/alignment/orientation labels and
  specimen, `vn-sys` device kinds, `vn-media` track kinds and `vn-ui` code labels follow. The
  generated multi-file PDF suffix and the page-total footer are English too. Screen slugs,
  serialized keys, paths and commands are unchanged.

### Known limits

- **The A7 synthesizer core is a foundation, not a complete Helm clone.** The bounded matrix,
  voice builder and audio-rate targets are present, but matrix source/target wiring is fixed at
  build time, envelope-time modulation, a second LFO, master effects and presets are open.
  A5 MIDI/MPE and A7.8 CLAP are not in this release.
- **The reference Audio page still has two fixed `Signal` voices.** `VoiceBuilder`, `VoiceAtlas`
  and `OscStack` are library machinery for a polyphonic page; the page itself is not yet that
  instrument.
- **A3 hardware evidence remains open.** Recorded device rows, measured loopback rows and the
  24-hour soak are not claimed by this release.
- **Effects and presets remain deferred.** `docs/AUDIO-SYNTH.md` records the remaining A7.3–A7.8
  gaps.

### Upgrading

- `VoiceNodes` gained `matrix`, `filter`, `gain` and `strip` fields. A custom `VoiceTemplate`
  that builds a struct literal must name them (`None` when the voice does not carry that node).
- `VoiceAssignment::retrigger` now reports `true` for any reused released or held voice in poly
  mode, not only for a same-note retrigger; `VoiceMode::Legato` stays `false`. Use the flag to
  emit a gate-off/gate-on pair, as `VoiceAtlas` does.
- `ModulationMatrix` now holds at most 16 rows and exposes 16 signed depth parameters; negative
  depth inverts the row. Source and target channels stay fixed when the row is added.
- `VoiceBuilder` now adds a shared LFO and a per-voice filter/velocity gain by default. The
  default `SimpleVoice` key layout is `VoiceSignal`, matrix, oscillator, envelope, filter, gain,
  strip; custom templates with their own keys are unchanged apart from the new `VoiceNodes`
  fields. Disable the shared LFO with `VoiceBuilder::with_shared_lfo(false)`.
- The generated multi-file PDF suffix is now `-sequence.pdf` instead of `-sequencia.pdf`.
- The reference application's copy is English; screen slugs, serialized keys, environment
  variables and commands are unchanged.

## 0.4.9 — audio A4 file and rate adapters (2026-12-15)

### Added

- **`vn-audio-file`** — a new MIT adapter crate for bounded WAV playback/recording. The
  streaming codec core (`WavDecoder`, `WavEncoder`, `AudioSpec`, `Limits`, `SampleFormat`)
  is an in-crate safe-Rust RIFF/WAVE implementation supporting PCM 8/16/24/32-bit and IEEE
  float 32/64-bit, standard and WAVE_FORMAT_EXTENSIBLE headers, with typed errors, non-finite
  refusal, integer full-scale clamping and partition-invariant blocks. The codec replaced the
  initial `hound` wrapper because `hound` does not expose 64-bit float; no external WAV codec
  dependency remains. `FileDecoder`/`FileEncoder` are the explicit `file` feature.
  `render_wav_through_engine` and `record_engine` use `Engine::render_offline`; the `live`
  feature adds the bounded `FileSource`/`FileSink` processors over SPSC rings, with
  underrun/drop counters and an allocation-guard test for their render path.
- **`vn-audio-rate`** — a new MIT explicit sample-rate adapter crate. `RateAdapter` wraps
  `rubato` (MIT OR Apache-2.0) with named `Fast`/`Balanced`/`High` profiles, fixed input
  blocks and caller-owned output blocks, a bit-exact 1:1 `bypass`, declared latency/tail/flush
  frames in `RateReport`, typed errors and quality tests. The crate is pure; no resampler
  enters `vn-audio` or `vn-audio-io`.
- **A4 delivery record** — `docs/AUDIO-A4.md` records the confirmed A4.0 decisions, the
  delivered slices, the test evidence, the limits (compressed formats, sample corpus,
  device-level composition) and the exit status. A3's hardware rows and soak remain
  separately open.

### Known limits

- **A3 hardware evidence remains open.** The platform-neutral A3 slices shipped in 0.4.8,
  but the recorded Windows/macOS/Linux hardware rows, real input-callback guard, measured
  loopback rows and 24-hour soak remain open. No hardware, measured-latency or bit-perfect
  claim is added by 0.4.9.
- **A4 extensions remain deferred.** Compressed codecs, a sample corpus and a device-level
  file+rate+device session with declared-latency aggregation are not in this release. The
  delivered adapter set covers WAV PCM 8/16/24/32 and IEEE float 32/64 with explicit file,
  live-ring and sample-rate adapters.

## 0.4.8 — audio A2, A3 device-truth slices and the Audio screen (2026-12-15)

### Added

- **Stable audio node identity** — `NodeKey(u64)` names the same logical node across graph
  builds. `EngineBuilder::add` takes a key, `Engine::parameters` and the target table use
  `(NodeKey, ParameterId)`, and duplicate keys fail with
  `GraphError::DuplicateNodeKey`. `Engine::node_key` and `Engine::node_id` expose the current
  build's mapping. `NodeId` remains the compiled slot returned by the builder and the address
  in the processor-facing `Event`.
- **Prepared audio graph plans and block-boundary install** — `EngineBuilder::build_plan`
  returns a `GraphPlan`; `Engine::install_plan` replaces the running plan at a block boundary
  without allocating, locking or losing the frame clock, pending schedule or counters. A cut
  can retain unchanged processors by stable key, a fade renders both plans for a caller-chosen
  window with an equal-gain linear mix and starts fresh processors, and the old plan is handed
  back by `Engine::take_retired_plan`. The engine refuses an install while a fade or an
  unreturned old plan is outstanding, and rejects pending events for addresses the new plan no
  longer declares.
- **Adapter plan handoff and stable target table** — `OutputHandle::install_plan` publishes a
  prepared plan through a bounded replacement queue and the callback installs at most one at a
  block boundary. A bounded return queue carries retired plans back to
  `OutputHandle::reclaim_retired`. The target table is fixed-capacity, keyed by stable
  `NodeKey`; a prepared plan registers new parameters off-thread, surviving targets are sent
  again for the new plan's first block, and values for keys outside the current plan are kept
  but skipped. `OutputStatus` adds `installed_plans` and `rejected_plans`.
- **Audio timing metadata and compensation** — `Processor` gains `latency_frames` and `tail`
  with safe defaults; `Tail` is `Frames(u64)` or `Unbounded`. The graph compiler aligns shorter
  node inputs and output channels with preallocated delay lines, refuses a path-latency overflow
  with `GraphError::LatencyOverflow`, and reports graph latency/tail plus per-node `NodeInfo`
  (declared and path values). The built-in frequency-dependent filters and the envelope declare
  `Unbounded`; generators and memoryless nodes declare zero. `OutputStatus` reports the installed
  plan's latency and tail. The fade-versus-cut click test is included.
- **Audio page rebuilt toward the A2 mockup** — the screen now has an engine strip (device,
  rate, block, graph latency, maximum tail and graph state), a signal-flow lane with stable
  keys and per-node latency/tail, ADSR curves on both channels, a prepared-graph card with the
  diff, retained-state count, transition choice and apply/discard controls, plus the output
  meter and diagnostics. A prepared filter replacement gives the filter a new stable key; a cut
  retains the other eight nodes, while a cut fresh or the default 20 ms fade starts all nine
  fresh. `Engine::new(plan)` is public for callers that build a `GraphPlan` off-thread.
- **A2 conformance and measurement** — the audio conformance test now compares direct, split
  and offline renders around a plan install (state-retaining cut, fresh cut and a 96-frame fade
  spanning blocks) at 44.1, 48 and 96 kHz. The allocation-guarded suite adds a 256-install
  alternating cut/fade soak that reclaims every retired plan. The render benchmark adds a
  compensated-parallel row for the compiler's alignment delay lines, and the baseline in
  `docs/AUDIO-CONFORMANCE.md` is refreshed.
- **A3 callback stress guard** — the device-callback render body is now covered under the
  allocation guard for a saturated 256-event queue over a 2,000-callback run and for every
  handled output sample format (float, signed and unsigned integer, and 24-bit). The cpal
  closure itself, real-device recovery and the capture path remain A3 work.
- **A3 plan recorded** — `docs/AUDIO-A3.md` states the device-truth contract, the A3.0
  decisions to settle before the adapter types change, the A3.1–A3.5 slices, the test matrix
  and the hardware evidence still owed.
- **A3.1 capture and clock** — `Duplex::start` opens an input and an output stream on one
  device for an engine with external input channels. The input callback converts every handled
  format into a bounded, preallocated SPSC ring; the output callback consumes it, zero-fills
  and counts an underrun, and an input overrun drops and counts the newest frame. `DuplexHandle`
  exposes the output control surface; `DuplexInfo`, `InputInfo` and `ClockRelation` report the
  negotiated formats, ring size and an unmeasured clock relation. `InputTiming`/`OutputTiming`
  and the input counters are on `OutputStatus`. `Output` remains output-only; no capture-only
  public stream is added.
- **A3.2 identity, default change and recovery** — `Request::device` and `DuplexRequest::device`
  take a typed `DeviceSelection` (default, name or stable identity). `OutputDevice` exposes the
  backend identity where available, its manufacturer, driver, typed kind and interface, address,
  direction support and a default flag that prefers identity over display name. Stream error
  callbacks classify every cpal `ErrorKind` into `StreamError` and record the last
  `StreamFailure`; `OutputStatus` and both handles expose `last_error` and `recovery_needed`.
  `Output::restart` and `Duplex::restart` stop the old stream and open a replacement on the
  control side. `DeviceChanged` is reported but is not a rebuild suggestion.
- **A3.3 measurement core and A3.4 guard/stress close** — `measure_round_trip` correlates a
  known stimulus with one or more captures and returns a `LatencyReport` with the upper-median
  round trip, the recorded external path, the device path, the spread, the capture count and
  the supplied `ClockRelation`; it refuses empty, zero-energy, zero-capture and
  external-path-as-long-as-the-round-trip cases. The allocation guard now also covers the
  saturated input ring and its drain and a 2,000-callback full-duplex run. The hardware
  loopback capture, the cpal closure and the real-device rows remain A3.5.
- **A3.5 capture recording surface** — `Capture::start` opens an input-only stream with a
  bounded interleaved `f64` ring (caller-chosen, default one second); `CaptureHandle::read` and
  `pending` drain it on the control side, and a full ring drops the newest frame and counts it.
  `Capture::restart` is the control-side stop/open operation. `input_devices` lists input
  endpoints with the same identity and structured metadata as outputs; `DeviceInfo` is the
  shared type and `OutputDevice` remains its alias. The `loopback` example plays a known
  stimulus through `Output`, records through `Capture` and feeds the pair to
  `measure_round_trip`. The recorded hardware rows and 24-hour soak remain.
- **A3.5 callback guard and soak harness** — the optional `alloc-guard` feature wraps the cpal
  data and error callbacks in `assert_no_alloc`; the instrumented binaries (the `soak` and
  `loopback` examples) install `assert_no_alloc::AllocDisabler` as their global allocator.
  `examples/soak.rs` runs a scheduled gain pattern, reports counters at intervals, reports
  classified stream errors and uses `Output::restart` on a recoverable error. A 3-second
  guarded real output smoke on Windows WASAPI shared passed with 302 callbacks and no
  allocation abort. `docs/AUDIO-A3.md` §10 is the device runbook; the recorded rows and
  24-hour soak remain.

### Changed

- **Breaking: control addresses use `NodeKey`.** `ScheduledEvent`, `ParameterTarget`,
  `ParameterInfo`, `Engine::parameter_value` and `OutputHandle::set_parameter` now name a
  stable key rather than a compiled `NodeId`. The reference application, its target sheet and
  the tests use the stable keys. An event or target for a key the current plan does not declare
  is rejected and counted as before.
- **A2.0's audio decisions are recorded.** A cut can retain unchanged node processors by
  stable key; a fade starts fresh processors and keeps the old plan alive for the window. The
  fade is equal-gain linear with a caller-chosen frame length (20 ms reference default). Tail
  reports sum serial node tails, take the maximum over branches, ignore a source's own
  generation and propagate `Unbounded`. The adapter owns the bounded replacement and return
  queues.

### Known limits

- **A3 hardware evidence is still open.** The A3.1–A3.5 platform-neutral slices, the capture
  recording surface and the guard/soak harness are in this release. No platform hardware row,
  real unplug/replug/default-change/stream-release row, measured loopback row or 24-hour soak
  has been recorded; the development host exposed no input endpoint. No hardware support,
  measured latency or bit-perfect claim is made. See `docs/AUDIO-A3.md`.
- **A4–A6 are not in this release.** File and rate adapters, musical time and host adapters,
  and backend quality remain planned in `docs/AUDIO.md`.

### Upgrading

- An application that builds an audio graph must choose one stable `NodeKey` per node and pass
  it to `EngineBuilder::add(key, processor)`. Use the returned `NodeId` for wiring and for
  `Event`; use the key for `ScheduledEvent`, `ParameterTarget`, `ParameterInfo`,
  `Engine::parameter_value` and `OutputHandle::set_parameter`. A duplicate key is a build
  error, and an event or target for a key the current plan does not declare is refused.
- `Request::device` and `DuplexRequest::device` now take `DeviceSelection` rather than an
  optional display name. Replace `None` with `DeviceSelection::Default` and `Some(name)` with
  `DeviceSelection::Name(name)` (or use `DeviceSelection::from(option)`); select a stable
  backend identity with `DeviceSelection::Id(id)`. A backend with no identity is selected by
  name and reports `id: None` in `output_devices`.

## 0.4.7 — audio A1, the Audio screen and the evidence baseline (2026-12-15)

### Added

- **`vn_ui::widgets::dropdown`** — a select box in the kit's palette, border and corner radius;
  the open list uses the page surface instead of egui's neutral grey. It returns whether the
  selection changed and keeps the caller as the owner of the value.
- **`vn_ui::widgets::slider_f64`** — the decimal sibling of `slider`: the same label, accent
  value badge, track and keyboard steps, with a configurable number of decimal places. The
  Audio page uses these controls for its device, rate, buffer and parameter surfaces.
- **`vn_ui::widgets::slider_log_f64`** — a logarithmic decimal slider with endpoint and
  decade tick labels, pointer and keyboard control, and the same palette and value badge. The
  Audio page's filter cutoff uses it so the audible low end gets more than a pixel of travel.
- **The Audio screen's stereo output meter** — the page now draws the widget designed in
  the former `audio-meter` mockup (now retired): a −60 to 0 dBFS
  scale for each channel, a peak hold that falls at 20 dB/s, a state pill for closed, silent,
  playing and clip, and a latched clip count with a `limpar` link. The hold and the latch live
  on the UI side; the callback adds only the peak atomics.
- **`OutputStatus::peak_left` and `peak_right`** — the output callback records the peak of
  channels 0 and 1 alongside the global peak. A mono stream reports zero on the right; an
  N-channel meter is still out of scope.
- **`Signal`, `Waveform` and `WAVEFORM`** — the generator now covers ten source shapes: sine,
  triangle (two-point PolyBLAMP), square and sawtooth (PolyBLEP), deterministic white, pink and
  brown noise, DC, a one-sample impulse and a repeating 20 Hz–20 kHz logarithmic sweep. Frequency
  smooths the pitch, the noise filter cutoff or the impulse rate as appropriate; `Dc` and `Sweep`
  ignore it. A `WAVEFORM` parameter event crossfades to the new shape; the render path still
  allocates nothing. `Sine` remains as the smaller sine-only node.
- **`Envelope`, `ChannelStrip`, `Mixer`, `DcBlocker` and `Filter`** — the reference voice and
  signal chain. `Envelope` is a sample-accurate ADSR over the audio signal; `ChannelStrip` is a
  smoothed gain in dB plus a stereo balance; `Mixer` sums any number of stereo channels and
  applies a master gain; `DcBlocker` is a 10 Hz high-pass with a click-free bypass; `Filter` has
  off/low-pass/high-pass/band-pass/notch responses, one-pole or topology-preserving biquad
  forms, logarithmic cutoff, Q, and smoothed cutoff/Q/form/type transitions.
- **Engine-owned parameter descriptors** — `ParameterDescriptor`, `ParameterChoice`,
  `ParameterKind`, `ParameterScale` and `ParameterFormat`, with `Processor::parameters()` and a
  `PARAMETERS` declaration per reference node. A descriptor carries the page label, unit,
  default, range and choice labels; the Audio page and future automation read the same data.
- **Audio measurement tests under `vn-audio/tests`** — a shared DFT/FFT harness in `common/`,
  plus tests for sine harmonics, PolyBLAMP alias reduction, noise slopes, the noise filter,
  calibration sources, gain/pan, mixer sums, one-pole/biquad cutoff and stopband responses at
  44.1–96 kHz, the DC blocker, ADSR timing, smoothed gain changes and metadata consistency. The
  `assert_no_alloc` binary now also drives the full two-voice chain with parameter events.
- **The Audio page's two-voice chain** — the approved mixer mockup is implemented: two channel
  strips with source, ADSR, gain and pan; a mixer with master gain and the transport; a DC
  blocker; a master filter with a log cutoff; a metadata-driven editor; and the existing stereo
  meter. The source picker, ADSR, gain, pan, master, DC switch, filter type/form/cutoff/Q and
  their labels and ranges all come from engine descriptors.
- **The Audio A0 evidence baseline** — bit-exact conformance tests for block partitions and
  preparation sizes at 44.1, 48 and 96 kHz, a dependency-free render benchmark on a named
  machine, the first edge-case review, and a written device-test protocol. The contract check
  map and measurement record live in `docs/AUDIO-CONFORMANCE.md`.
- **Lossless audio parameter targets and readback** — `ParameterTarget`, the sorted
  `ParameterInfo` map from `Engine::parameters`, `Processor::parameter_value` and
  `Engine::parameter_value` (target readback, not smoothed DSP state),
  `Engine::process_with_targets`, and the target table behind `OutputHandle::set_parameter`.
  Targets apply at the next block start before scheduled events at that frame, have reserved
  per-node capacity, and never travel through the scheduled-event queue. This was the first A1
  slice in `docs/AUDIO-CONTROL.md`; the public offline driver followed in slice 3.
- **Absolute audio event scheduling** — `ScheduledEvent` names an absolute frame, and the engine
  retains future events in a schedule ordered by frame and arrival sequence. `EngineBuilder`
  sizes it with `with_scheduled_event_capacity` (default 1024). Late, unknown, non-finite and
  over-capacity events are rejected and counted; same-frame events apply in arrival order; a
  target still wins at the block's first frame and survives a full schedule. `Engine::reset`
  clears the pending schedule and keeps targets. The device callback queues scheduled events,
  submits each drained event once, and reports engine rejections and queue refusals through
  `OutputStatus::dropped_events`. The benchmark gains target and scheduled-event rows.
- **Public audio offline render driver** — `Engine::render_offline` renders a chosen span from
  the engine's current frame into caller-owned planar buffers in bounded blocks. It validates
  channel counts and lengths first, applies the first targets and schedule once, retains future
  events, copies external input and returns typed `OfflineError` refusals. It allocates its block
  scratch once and is not a callback function. Tests cover current-frame start, future retention
  across calls, external input, buffer errors, zero-frame no-ops and bit-exact equality with
  direct and split renders with the same targets and schedule at 44.1, 48 and 96 kHz.

### Changed

- **The Audio page now shows the signal chain.** The single source and gain card is replaced by
  two channel strips, a mixer with master gain and the transport, a master filter card and the
  DC blocker. The transport opens the voice gates and lets the ADSR release finish instead of
  muting a final gain.
- **The Audio page's controls are descriptor-driven.** The label, range, unit and choice labels
  for every node parameter come from `vn-audio`; the page no longer owns a second copy of the
  waveform list, filter types or numeric bounds. The gain is shown in dB, pan keeps its centre
  tick and L/R value, and the filter cutoff uses the kit's logarithmic slider.
- **The Audio page's immediate controls use the target rail.** Each control writes a
  `ParameterTarget` through `OutputHandle::set_parameter` instead of constructing a frame-zero
  event. Queue pressure can no longer lose the final control value.
- **Audio reset is documented as DSP-only.** `Engine::reset` clears node DSP history, the frame
  count and pending scheduled events but keeps parameter targets, a caller restores settings
  through the target rail, and cumulative drop counters survive. The reset tests now cover every
  reference target.
- **Breaking: the engine's public event input is absolute.** `Engine::process` and
  `Engine::process_with_targets` now take `&[ScheduledEvent]`, not `&[Event]`; `Event` remains
  the block-local value a `Processor` receives. `OutputHandle::send_event` takes a
  `ScheduledEvent`. The reference application's immediate controls already use targets and need
  no change.

### Fixed

- **Audio reset no longer clears an open envelope gate.** `Envelope::reset` kept its history
  reset but also forced the gate target closed, so `Engine::reset` lost a parameter target that
  the contract promises to preserve. The gate now survives, an open gate starts a fresh attack
  on the next block, and the reset test covers every reference parameter.
- **`Gain` safety-clamps a finite out-of-range value.** The node accepted any finite target,
  including values that could overflow the signal to infinity. It now clamps to `0..16` (about
  +24 dB) while the declared editor range stays `0..2`, and the readback reports the clamped
  target.
- **Audio drop counters survive reset.** `Engine::reset` used to clear `dropped_events` and
  `dropped_targets`; the callback's status accounting derives drops from those cumulative
  counters. They are now lifetime diagnostics and are not cleared by a reset.

### Security

- **`ecdsa` is updated to 0.17.1.** The 0.17.0 release is subject to
  [RUSTSEC-2026-0675](https://rustsec.org/advisories/RUSTSEC-2026-0675) for P-521 prehash signing.
  The fixed release removes the affected version from the lock; this workspace does not include
  the P-521 curve, so the vulnerable path was not reachable.

### Upgrading

- An application that called `Engine::process` or `OutputHandle::send_event` with a block-local
  `Event` must construct a `ScheduledEvent` with an absolute frame (usually the current
  `Engine::frame_position` plus the intended offset) or use `ParameterTarget` for an immediate
  control. A processor still implements `Processor::process` over `Event`. Engines that need
  more than the default 1024 pending events must call
  `EngineBuilder::with_scheduled_event_capacity` before `build`.

## 0.4.6 — capabilities as modules and the audio foundation (2026-12-14)

### Added

- **`vn-audio`** — the pure real-time audio engine, **MIT licensed**. Planar `InputBlock`/
  `OutputBlock` views, the `Processor` contract, an insertion-ordered compiled graph with
  typed refusals, sample-offset `Event::Parameter`, and the first two nodes, `Gain` and
  `Sine`. `Engine::build` prepares every scratch buffer off the audio thread; `Engine::process`
  allocates nothing and a separate `assert_no_alloc` test binary enforces the render path. No
  I/O, clock, thread, socket or `unsafe`.
- **`vn-audio-io`** — the cpal output layer, **MIT licensed**. Device enumeration,
  exact-rate/exact-channel stream selection, typed conversion for the sample formats cpal
  offers, a bounded lock-free parameter queue, sub-block rendering for larger device callbacks,
  and live peak/clip/error/overflow counters. The cpal stream stays with its owner; the
  `OutputHandle` carries only the queue and atomics to the UI.
- **The reference application's Audio screen** (feature `audio`, in `full`): a sine → stereo
  gain graph with a live meter, device/rate/buffer controls, start/restart/stop, and the
  counters the callback publishes. `docs/AUDIO.md` records the real-time contract, the
  current gaps and the non-goals; the audio crates are the recorded MIT exception to the
  workspace's AGPL.
- **`vn_graph::memo`** — `Memo` and `evaluate_memo`: a node's outputs are reused when its
  kind, label, parameters and input values are unchanged, so a canvas re-runs the dirty
  branch instead of the whole graph. The key is compared by equality (a hash collision would
  reuse a value the node never produced), the memo is bounded by the graph, a failure is
  never remembered, and `Evaluator::cacheable` (default `false`) is how a node that reads
  `Env` — a clock — refuses to be frozen.

### Changed

- **`vn_ui`'s `markdown`, `document` and `nodes` are features, off by default.** An
  application names what it paints; `kit` enables all three. A build with none of them no
  longer compiles `vn-doc`, `vn-graph` or `pulldown-cmark`.
- **The reference application is composed of capabilities.** `net`, `pdf`, `doc` and `sys`
  are features; `full` (the default) is all four, and `--no-default-features` is the window
  with the suite's own screens and no product capability. The lean graph is 166 crates
  against 301 for the full product on Windows.
- **`toml` is gone from the workspace.** The configuration is JSON; the TOML round trip and
  its migration tests were replaced by the JSON ones they now describe.
- **The gate compiles both extremes**: `vn-ui` with no features, the demo with no
  capability, and an all-features test run for the modules and tests those builds hide.

### Fixed

- **A directory listing takes the sorted first 200 entries, not whichever 200 the filesystem
  returned first.** `list_directory` used to stop reading once it had 201 entries and sort
  only those, so macOS could omit names the Windows and Linux runs included. It now keeps the
  alphabetically first 200 while reading; the capped list and the “há mais” marker are the
  same on every filesystem.

### Upgrading

- An application that uses `vn_ui::markdown`, `vn_ui::document` or `vn_ui::nodes` must enable
  the module in its `vn-ui` dependency, for example
  `vn-ui = { git = "https://github.com/vecnode/vn-core", tag = "v0.4.6", features = ["kit"] }`.
  The module paths are unchanged.
- `vn-graph`'s `Evaluator` has a new defaulted `cacheable` method, so existing implementations
  compile unchanged; they keep the old re-run-everything behaviour until they return `true`.
- The reference application's `full` feature now includes `audio`, so a default build of
  `vn-core-demo` compiles `cpal`. On Linux that needs the ALSA development package
  (`libasound2-dev` on Debian/Ubuntu, `alsa-lib-devel` on Fedora). Build with
  `--no-default-features` (or without the `audio` feature) to keep the old, dependency-free
  graph. The two audio crates and the new `docs/AUDIO.md` are the place to start.

## 0.4.5 — the canvas, and the product screens read again (2026-12-10)

### Added

- **`vn_ui::code`** — a snippet's own surface: `view` draws code with a line-number gutter and
  never wraps, `editor` highlights as it is typed, and `highlight` turns a language's comments,
  strings, numbers and keywords into coloured runs. The tokenizer is a lexer, not a parser, so
  half a program still colours; it is tested with no window, and a fence this crate has no keywords
  for is drawn as code with one colour rather than refused.
- **`vn_ui::markdown::document_with`** — the same block-by-block paint, with each code block
  reporting the language and text of the one a reader asked to open. `document` is the same call
  with no receiver, so the `abrir` action appears only on a page that can do something with it.
- **`vn_doc::bib`** — a dependency-free BibTeX reader: entries in any order, nested braces,
  quoted values, `@comment` skipped, a malformed entry dropped without losing the ones after it,
  and `author = {A and B}` split into two names. The window reads the file; the parser does not.
- **`vn_net::services`** — the conventional service for a TCP port: `service`, `describe` and a
  table of 43 names with one sentence each, covering every port `scan::COMMON_PORTS` probes. It
  is a table, not a banner grab: a completed connect still says "answered", and the page says
  which service usually asks for that socket.
- **`vn_doc::preview`** — the page the converter is about to draw, before it draws it: cover,
  title, headings and body composed by the same code as the PDF, with a page count and the
  blocks the page shows. Processar's preview is this document, not a specimen standing in for it.
- **`vn_ui::markdown::links`** — every link in a parsed answer, from paragraphs, lists, quotes and
  tables. It exists because the chat can open one; the parser also stopped dropping a tight list
  item's link style, which had made `- [a](url)` plain text.
- **`vn_net::ollama::ToolDef`** — the `tools` array `/api/chat` accepts, as a value the caller
  supplies: `chat_stream` takes the offered tools and reports each `tool_calls` entry as it
  arrives, so a model can propose one without the window pretending it has already run.
- **`vn_net::ollama::ModelShow`** — what `/api/show` says about a model: its capabilities, the
  context window its metadata names, and its parameter size, quantization and family. `show`
  returns it once per model, and `chat_stream` can carry the window into the request as
  `num_ctx`, so the budget a caller trims against is the budget the server is given.
- **`ChatStats::eval_nanos`** — the server's own generation time, beside the token counts. It is
  what a tokens-per-second figure divides by; a server that does not report it yields zero and
  the page shows no rate rather than a made-up one.

### Changed

- **`vn_ui::nodes`** — four things the canvas was getting wrong, all of them visible:
  a node's header rule is laid down *before* its outline, so the border is no longer broken at
  the two corners it crossed; the grid dot has a colour of its own (the page mixed with the
  faintest text) instead of the hairline token, which at one pixel in the light palette sat
  too close to the page to see; the inspector's number fields wear a text field's fill and
  hairline rather than a button's grey slab; and the output values are no longer painted in
  green beside the pins, outside the node they belong to — the inspector still lists them.
- **The inspector's Collapse acts on the whole selection.** The fields describe one node, but
  the button speaks for every selected one: it folds them together as a single undo step, says
  how many, and turns into Expand when they are all already folded.
- **The canvas frames the graph in the rectangle the window keeps.** The view's last pan is
  clamped to the space the inspector and the page leave it, so a node at the edge cannot be
  dragged under a panel and become unreachable.
- **`vn_net::scan::scan_streaming`** — the sweep reports each host as it answers, so a page
  fills while it works instead of after it finishes; `scan` is the same call with a no-op
  observer. `SUBNET_TIMEOUT` drops from 300 ms to 150 ms, which halves a `/24` sweep's worst
  case — a local host refuses a closed port in under a millisecond, so the timeout only ever
  pays for a filtered one.
- **The demo's reader** no longer offers "Abrir no sistema": the button resolved a
  `library/`-relative name against the folder rather than the file and did nothing.
- **Processar reads as four steps, and the preview is the document.** The converter used to be
  three columns of controls with the one action at the bottom. It is now the source queue, the
  document, the PDF and its output, in that order, with the convert button in the strip the eye
  lands on first. The queue has a numbered row per file and a drop zone; the composition is two
  even columns of labelled sliders (margin, body, leading, title scale, and the code face's own
  scale) with an orientation and an alignment; the preview beside them is laid out by the same
  code as the PDF, and a Markdown file that is dropped anywhere on the page joins the queue.
- **The sliders are a control, not a grey line.** Each one is a 52-point row: its name, the value
  in an accent badge, a full-width track with a visible minimum and maximum, click-to-place and
  drag, and arrow, Page Up/Down, Home and End from the keyboard. The value is read out to the
  accessibility tree, so a screen reader hears the number the drag is changing.
- **The assistant owns the page, and the Ollama panel docks to its right.** The page has no
  heading: the conversation starts at the top and takes the width and the height the window
  has. `Ollama` and `Código` are a right-hand column at the chat's own height — not a floating
  window — with the `Ollama e código` toggle at the chat's top right and the panel's chevron as
  the way back. The column keeps at least 420 points for the chat, shrinks when the window does,
  and closes rather than drawing a sliver when there is no room for both. The send and stop
  circles, the toggle and every painted button report their role and name to the accessibility
  tree.
- **`Screen` gained `shows_header` and `fills_width`.** A page that is its own surface — the
  conversation, a canvas, a full-window editor — says no to the heading and to the reading
  measure, and the shell gives it the content width without wrapping it in a second scroll area.
  Both default to the prose page, so no existing screen changed.
- **The line under the composer says what the conversation has cost.** It reads
  `2 turnos · 325 tokens · 122 tok/s`: the questions asked, the tokens the model wrote, and the
  rate it wrote them at, summed over the whole conversation including a tool continuation. The
  hover text gives the total prompt-plus-reply count, and the rate is omitted when the server
  did not report its generation time.
- **A proposed tool is a card with a decision.** `/api/chat` now carries the six read-only tools
  this window offers (`system_info`, `disk_usage`, `list_directory`, `read_text_file`,
  `bibliography_search`, `port_lookup`), and a `tool_calls` entry arrives as a pending card with
  the arguments it asked for and `Executar` / `Recusar`. Nothing runs before the click; a run
  reports `concluída`, `falhou` or `recusada`, the result is folded behind `resultado`, and the
  worker continues the conversation with it. A second click cannot run the same call twice.
- **The conversation is one history, answers included.** The worker kept only the person's
  turns, so the model was asked to continue a conversation it had never answered. User and
  assistant turns now go into the same `Arc<Mutex<Vec<ChatTurn>>>` the page is rendered from, and
  the model is sent that history with each tool result appended after the turn that asked.
- **Conversations survive the window.** They are written to
  `data/sessions/conversations.json` after every turn: the current one opens on launch, the panel
  lists them newest first with their turn count and date, `nova` starts another, a click opens
  one, and a two-step trash asks before deleting. The file is atomic and tolerant: a missing or
  damaged one starts an empty book and leaves the old file where it was.
- **The prompt is kept inside the model's window.** `/api/show` now gives the context a model
  declares, the panel shows the window in use and what the last prompt took, and every request
  asks Ollama for that window (`num_ctx`) instead of accepting its smaller default. The working
  window is capped at 32 768 tokens — a model that advertises 200k does not get a 200k KV cache
  on a desktop — and the oldest messages that do not fit are left out, with the count shown under
  the meter. When the model declares nothing the window is 8 192 and the panel says it is assumed.
- **A tool no longer blocks the worker.** `Executar` starts the tool on its own thread, the card
  becomes `em curso` with `Cancelar`, and the action loop keeps answering Stop and the other
  pages. A supervisor gives the call 30 seconds, a timeout is a visible failure, and a cancel
  sets the flag the executor checks between its bounded steps; a late result from a cancelled run
  is ignored by its run identifier.
- **An answer can be quoted and its links opened.** A turn has `copiar`, the composer's note has
  `copiar conversa` (the whole transcript as Markdown), and every link in an answer is a button
  that hands its address to the browser — including the links inside lists and tables.
- **The Bibliography screen reads the `.bib` without Zotero, and finds the managers.** It was an
  error card whenever `zotero.sqlite` was absent, even with a readable file next to it. The file
  is now parsed and listed (key, title, authors, year), `ver texto` shows the source, and the
  Zotero library is a presence badge rather than a precondition. The dead `Abrir .bib` button is
  gone; `Procurar bibliotecas` scans the Zotero, Mendeley and EndNote folders and the `.bib` and
  `.ris` files under Documents and the Desktop (bounded in depth, entries and bytes), lists what
  it found with a filter, and can point the window at a `.bib` it found.
- **The Tasks page has a job board again.** Running and finished jobs are listed with their phase
  and a `cancelar` button; `limpar concluídos` forgets the finished rows. Cancelling is the one
  control a running job needs and the one the page had stopped offering.
- **The Network page says what each open port usually is.** The bare `135, 139, 445` row became one
  card per host with a port, its conventional name and one sentence on what answers there and why
  it matters, in the page's own language. A port with no name is still listed and says so.
- **`--theme` wins for the launch it was given on.** The flag was applied and then overwritten by
  the saved configuration, which is why a screenshot of the light palette could come out dark.
  The override now reaches the window as a starting value and is still not written back.

## 0.4.4 — the stream that can be stopped

### Added

- **`vn_net::stream`** — one `POST` whose answer is handed over a line at a time and can be
  ended from another thread. `Abort` keeps a handle on the socket, so `abort()` shuts the
  connection down and a read that is blocked returns: the difference between a Stop button
  and a flag that only the next read would notice. A chunked answer and one delimited by the
  close are both read, both capped while reading, and a request is refused before it opens a
  connection if it was already aborted. `https` is refused with the reason rather than
  upgraded silently — a TLS connection has no exterior handle here, so Stop would stop the
  drawing and leave the server generating.
- **`vn_net::ollama::Client::chat_stream`** — the `/api/chat` request with `stream: true`,
  reporting `ChatDelta::Thinking`, `ChatDelta::Content` and `ChatDelta::Tool` as they
  arrive, and returning the `ChatStats` the server sends on its last line. `parse_delta` and
  `parse_counts` read one recorded line with no socket, so the wire format is tested without
  a daemon.
- **`vn_net::fetch::Strict`** — the `vn_media::Fetch` seam, implemented once: a `GET` that
  refuses every address this machine owns (loopback, private, link-local, carrier-grade NAT,
  benchmarking and reserved) and pins the connection to the address it checked by filtering
  inside ureq's resolver, rather than resolving once to check and again to connect. Redirects
  are followed here, five at most, and each one is re-checked: a public host that redirects
  to `file:` or to `10.0.0.1` is a refusal with a sentence. `is_public` is public too, so a
  caller can ask the same question the fetch asks.
- **`vn_net::fetch::Strict::allowing_loopback`** — the same policy with loopback admitted,
  for a test server. It exists because the test that proves a redirect is followed needs a
  server it can host; an application must not offer it an address a person pasted.
- **`vn_net::connectivity::survey`** — the whole picture a Network page draws: the name
  lookup with how long it took, three public endpoints whether they answered or not, and one
  `Verdict` from the two signals (offline, DNS only, reachable only, online). The interfaces
  stay the caller's — `vn_sys` reads them, and an application adds them with
  `Connectivity::push_adapter`, which keeps the traffic totals — so this crate does not pull
  a system-information dependency into every application that fetches a file.
- **`vn_net::github::{OwnerKind, Repository, owner_url, parse_owner, parse_repositories}`** —
  an account's public repositories as data: the endpoint for each kind of owner (a person's
  account and an organisation answer at different paths, and the wrong one is a 404), and
  permissive parsers that skip a row with no name or no clone URL rather than failing the
  page. Paging and cloning stay in the application.
- **`vn_pdf::render`** (feature `render`) — bytes in, a page out as RGBA8 on white, for a
  window that shows a document rather than describing it. The width is raised to a readable
  minimum and the scale is clamped to `MAX_SCALE` and the `MAX_WIDTH`/`MAX_HEIGHT` budget
  before the allocation, which is the discipline `load` already keeps. Off by default: a
  consumer that only reads text does not link a rasteriser.
  `Raster::has_ink` exists so a caller can tell a blank page from a renderer that broke.
- **`vn_ui::markdown`** — the text a model writes, as blocks, and the blocks as widgets. The
  parser (`Block`, `Span`, `Style`, `parse`, `plain_text`) is pure and knows nothing about
  egui; `document` draws each block into the widget that fits it, at the page's measure and
  in the palette in force. An unclosed fence is read as a code block running to the end of
  the input, which is what a streaming answer needs. The kit gains `pulldown-cmark` for it.
- **`vn_doc::specimen::preview_pages`** — the pages a conversion would produce for the
  specimen document under a set of options: the body laid out once to learn which page each
  heading lands on, then the whole document — front matter, contents and body — laid out
  again so the contents names the pages a reader would turn to. The metrics are the caller's
  (`font::Faces` for the writer, the installed fonts for a window), so a preview and the PDF
  it previews are the same layout rather than two renderers that agree today.

### Changed

- **The reference application is the product now.** `vn-core-demo` carries the thirteen
  screens ported from `vn-personal` beside its own, the worker that fills them and the host
  half that reads the machine, so every crate in the suite has a consumer that runs at every
  launch. The window opens on fifteen screens, and the four capabilities above are what they
  are drawn from.
- **The network audit checks the door, not the absence of one.** The application speaks to a
  model server and downloads media, so its graph has a socket; `audit network` now fails
  unless every socket crate reaches the application through `vn-net`. It also had a parser
  bug that let it pass without looking: `cargo tree` indents every line but the root, and the
  audit read the drawing characters as the crate name, so the old check would have passed for
  a graph with a socket in it.
- **`vn_net::ollama::OllamaError` gains `Stream`**, carrying a `stream::StreamError` so an
  aborted turn is distinguishable from a server that failed. An exhaustive `match` over the
  enum in a downstream application needs one more arm.
- **The rail scrolls.** `Chrome` puts the rows in a `ScrollArea` and keeps the foot pinned, so
  a product with fifteen screens no longer needs a taller minimum window: the rows move and
  the privacy line stays where it is.
- **`vn_ui_test::Drawn` records a clip rectangle per string**, and `Drawn::visible` returns
  only what a person could actually see. A row scrolled out of a rail is still *painted* —
  egui emits it with a clip that excludes it — so `contains` was never the same claim as
  "this is on screen".

## 0.4.3 — the model server, streamed

### Added

- **`vn_net::ollama::Client::supports_tools`** — `/api/show`, read for the one capability a
  model picker filters on, instead of asking a second client.
- **`vn_net::ollama::Client::pull`** — `/api/pull` as NDJSON: every line becomes a
  `PullProgress` with its status, bytes and total, and a caller that shows one message per
  whole percent does the de-duplication because that is a presentation decision.
- **`vn_net::http::Client::post_lines`** — a bounded line reader for an NDJSON answer, so
  the pull and a streaming chat share one transport that stops at a cap and never holds the
  whole stream.
- **`vn_net::http::Client::patient`** — no whole-call deadline, with the connection and
  response reads still timed out. A local model's first token can take longer than a web
  request's total budget; a dead server is still reported.

### Changed

- **The Ollama client is patient by default.** The suite's four requests were on the same
  twenty-five-second budget as a GitHub call, so a slow model was reported as unreachable.

## 0.4.2 — the page on screen, the ports, and the devices

### Added

- **`vn_ui::document`** — the painter for a laid-out page: `Paper` implements the engine's
  `Metrics` through the fonts egui already has installed, and `draw` turns one page of
  runs, fills, hairlines and pictures into pixels at whatever rectangle a card gives it.
  The scale is the rectangle's width over the paper's, so a thumbnail and a full preview are
  the same drawing at two factors. A picture is a labelled placeholder: its bytes are the
  caller's and are not in a `Layout`.
- **`vn_net::scan`** — the port scan: a plan (`/24` over the common ports, or one host over
  every port), a fixed worker count over one shared work list, a connect timeout per kind
  of scan, and a cancel checked before every connect. `Found` says which host answered on
  which ports, sorted; "answered" is the claim, not "open service".
- **`vn_sys::devices`** — the device inventory: the `pnputil /enum-devices /connected`
  parser, the `lsusb` parser, `Kind`, `Device`, `grouped`, and `inventory()` through the
  suite's one process runner. A class GUID is matched rather than a localised class name,
  and a line the tool did not mean to print is skipped.

### Changed

- **`vn-sys` depends on `vn-platform`** for the device lister, so a device check cannot
  grow a second process spawner. `vn-sys` remains the only crate that reads host facts.
- **`ureq` is built with `rustls-no-provider` and the RustCrypto provider.** The suite used
  to enable ureq's `_ring` feature, which put `ring` in every application that depended on
  `vn-net`; that is the one thing the "no C" promise refuses. One provider now serves the
  suite's HTTP client and the applications' own TLS, so `ring` and `aws-lc-sys` are gone
  from the graph.

### Upgrading

Nothing changes in an existing call. `vn_ui::document` needs the fonts installed by
`vn_ui::fonts::install`, which the shell already does.

## 0.4.1 — the media reader, and a probe that does not download the film

### Added

- **`vn-media`** — the downloader's format knowledge, moved out of vn-personal and split
  from its socket. `page` scans an HTML document for the address a player uses, in the
  page's own order of trust, and says which refusal it is when there is none (no element,
  a JavaScript player, an inline blob, DRM). `hls` reads master and media playlists: the
  variants with bandwidth, resolution and codecs, the segments, the initialisation map, and
  the two features a downloader must refuse (encryption and byte ranges). `naming` turns a
  response into one safe path component and picks a free name instead of replacing a file.
  `download` writes through a `.part` file beside the destination, caps every body while it
  is read, and applies one running total to a concatenated HLS stream, which the old path
  did not.
- **`vn_media::probe`** — what a link contains before it is fetched: a `Range` of the first
  window, the ISO-BMFF box walk (`ftyp`, `mvhd`, `trak`/`mdia`/`stsd`, `mehd`), and an HLS
  variant list. A `moov` after a large `mdat` is reached by adding the `mdat`'s declared
  size, not by reading it; a box that claims more than the file holds is refused; and a
  size or duration the container did not state is `None`, never a guess. The probe counts
  its requests and stops at a budget, reporting what it has.

### Changed

- **The transport is a seam, not a client.** `vn_media::Fetch` is one `GET` method, and the
  caller implements it. That is deliberate: vn-personal refuses private addresses, connects
  to the address it validated and rechecks every redirect, while a test server is loopback
  by construction. One built-in client would weaken the first guarantee or forbid the
  second. The format code is shared; the socket policy stays with the application that can
  prove it.

### Upgrading

A downloader now calls `vn_media::download(&client, url, folder, &Settings::default(),
cancel, &mut progress)`. `Settings` carries the whole-output cap, the segment cap, the
document cap and an optional variant index.

## 0.4.0 — the writer, the faces, and the book

### Added

- **`vn_doc::pdf`** — the PDF writer, moved out of vn-personal's host: a laid-out document
  becomes a linear PDF with one object table, selectable text through a `ToUnicode` map,
  bookmarks from the headings, link annotations at the rectangles the layout placed, and
  every stream compressed with `miniz_oxide`.
- **`vn_doc::font`** — the three bundled faces, read from their own tables and measured
  through `harfrust`. The bytes a line is measured with are the bytes the writer embeds, so
  a preview cannot drift from the PDF.
- **`vn_doc::outline`** — front matter, headings, chapter-and-section numbering, and the
  split that leaves a malformed block in the document rather than failing it.
- **`vn_doc::convert`** — the book: several prepared parts become one layout, with one cover,
  one contents page whose numbers are the pages a reader turns to, and a page counter that
  runs across the parts. It is pure: the caller reads and measures, the engine decides.

### Changed

- **`vn-doc` now embeds the bundled Inter and JetBrains Mono faces** and depends on
  `harfrust` and `miniz_oxide`, both pure Rust. The crate is still in the purity audit: no
  file, clock, thread or socket.
- **`vn_doc::model::options()` is the one Markdown dialect.** The model, the outline and a
  caller that scans for images all parse through it instead of keeping three copies.

### Upgrading

`vnp_core::docproc`'s re-exports are gone in vn-personal 0.4.0; a caller names
`vn_doc::ConvertOptions`, `vn_doc::layout` and so on directly. The engine's own API moved
without a behaviour change, which the corpus harness proves.

## 0.3.10 - a switch, a slider, and a gate that documents

### Added

- **`widgets::switch` and `widgets::slider`** - the two controls a settings page is made of,
  drawn from the palette instead of the platform's chrome. The caller owns the value; each
  returns whether it changed.

### Changed

- **`cargo xtask ci` now documents the workspace**: `cargo doc --workspace --no-deps` with
  `RUSTDOCFLAGS=-D warnings`, next to `fmt`, `clippy` and the tests. The release job was the
  first thing to document a crate, so a link into a private module could only fail a release
  and never a pull request. 0.3.9 shipped two of those.
- **`AGENTS.md` writes the release procedure down**: merge the pull request with a squash,
  tag `main`'s own commit, push the tag, reset `dev` to `main`. A tag cut on `dev` can never
  be released, because the squash produces a new commit.

### Upgrading

Nothing changes in the API.
## 0.3.9 - the document engine, and a table that measures its cells

### Added

- **`vn-doc`** - the Markdown-to-pages engine, moved out of vn-personal intact:
  `model` (pulldown-cmark events into blocks), `layout` (blocks onto pages, measured through
  a caller-supplied `Metrics`), `template` (Folio and Relatorio as data), `specimen` (a small
  document a preview can draw) and `ConvertOptions` with the alignment, the three gaps and
  the page furniture. Its 68 tests came with it. The crate is pure in the suite's sense - no
  clock, thread, socket or file - and the purity audit covers it.

### Changed

- **`widgets::table` lays its columns out from what they hold.** Every cell is measured
  before a row is drawn: at an unbounded width, in a child `Ui` that is invisible and
  disabled, so nothing reaches the screen and a button inside a cell cannot be pressed by
  the act of measuring it. A column's width is the widest cell it holds, never narrower
  than its own heading, and the columns share the table's width in proportion to that.

### Fixed

- **A flexible column no longer shares the room equally with every other one.** Equal
  shares gave a heading and a forty-character path the same width, and the path is what
  ran into the column after it.

### Upgrading

`vn-doc` is a new crate, and `pulldown-cmark` arrives with it. Nothing changes in
`vn-ui`'s API: a caller that authored `Column::at(label, width)` keeps exactly that width;
a caller that used `Column::new(label)` gets a width its cells fit in, measured from the
first forty rows. The PDF writer and the bundled faces follow in 0.4.0.
## 0.3.7 — the platform keeps its archive optional

### Added

- **`vn_sys::disks()`** — the machine's total and available disk space, read on demand
  because a disk can be plugged in while the window is open.
- **`vn_sys::networks()`** — every interface with its addresses, MTU, hardware address and
  traffic counters, sorted by name, for the pages that show "which address is this
  machine on".
- **`vn_sys::kernel_version()`** — the kernel version, when the platform reports one.

### Changed

- **`vn-platform/archive` is a feature, off by default.** `vn-net` (the installer) enables
  it, so an application that never unpacks a release archive no longer compiles `zip` or
  its compression backends.
- **`sysinfo` is built with only `system`, `disk` and `network`.** The component and user
  tables are not read by any crate in the suite.

### Upgrading

Nothing changes for the rest of `vn-platform`'s API. An application that called
`vn_platform::archive` (or `unpack_zip`) enables the `archive` feature on its
`vn-platform` dependency; `vn-net` already does. `vn_sys::Facts` is unchanged.

## 0.3.6 — the editor keeps its work

### Added

- **`JsonFile::load_bounded(max)`** — a document's size is checked before it is parsed, so a
  hand-edited graph is refused with a sentence rather than read into memory. The demo caps
  `graph.json` at 4 MiB.
- **The demo's graph document** — `JsonFile<GraphFile>` at `paths.data_file("graph.json")`,
  loaded at startup and saved with Ctrl+S or the Save button on either editing page. A missing
  file keeps the seed; a corrupt or oversized one keeps the seed and shows the reason.
- **Copy, paste and duplicate** — Ctrl+C copies the selected nodes and the wires wholly inside
  the selection, Ctrl+V pastes with an offset, Ctrl+D duplicates. One undo removes the whole
  copy: `Command::Batch` applies and reverts a group atomically.
- **The window's undo** — Ctrl+Z / Ctrl+Shift+Z work on the Graph worksheet as well as the
  Canvas. A focused text field keeps its own undo. `CanvasState::set_external_undo(true)` lets
  an application own the shortcut while the canvas keeps its toolbar and API.

### Fixed

- **Charts** — title above the plot, wider label gutters, headroom at both ends, round ticks
  (`2.5, 5, 7.5, 10`) and no trailing `.0`.
- **Collapsed nodes** — sized by the header, and the pin names are no longer painted into it.
- **Wire drags** — a drag starts at the press origin, not at the point where egui's threshold
  was crossed; a release inside a node body attaches to the nearest input within 28 px.
- **Theme switch** — the canvas drops its laid-out galleys when the palette changes and once
  more on the frame after, when the font atlas has settled, so labels never vanish.

### Upgrading

`Command` gains `Batch(Vec<Command>)`: an application that matches it exhaustively must add the
arm. `CanvasState` gains `set_external_undo` and `focus_id`; `GraphFile` implements `Default`.
Everything else is additive.

## 0.3.5 — the canvas, and the document

`vn-graph` learns to write and read itself; the kit learns to draw and edit a graph; and the
reference application gains a **Canvas** tab where the pointer does the wiring, so the release
is visible without writing a line of code.

### Added

- **The graph document** — `GraphFile`, `NodeFile`, `PinFile`, `ParamFile`, `LinkFile`,
  `PinAddrFile`, `PinSideFile`, `PinTypeFile`, `ValueFile`, `FloatFile` and `FileError`, behind
  a `file` feature that is on by default. `Graph::to_file` writes the document;
  `GraphFile::into_graph(&Limits)` checks the schema version, every id, every pin, every type,
  every count, every length and every cycle *before* it builds anything, so a hostile or
  hand-edited file is a sentence naming the node or the link. A non-finite float is `"nan"`,
  `"inf"` or `"-inf"` rather than serde's `null`, so a value a node produced round-trips.
- **`Graph::insert_existing`, `Graph::insert_link` and `Graph::link_to_input`** — the doors a
  load and an undo need. An insert is atomic: a refused link leaves the graph as it was.
- **`vn_ui::nodes`** — the canvas. `Transform` (pan and zoom, clamped to 0.25–2.0, a non-finite
  value replaced by the identity), `Metrics` and `CanvasStyle::from_theme`, the pure geometry
  (`node_rect`, `pin_pos`, `wire_points`, `hit_test`, `graph_bounds`), the `show` /
  `show_with_report` entry point, `CanvasState`, `GraphChange`, `Scratch` (a bounded galley
  cache), `Command`/`History` (a 100-command undo log that merges a parameter edit), and
  `palette`, `inspector` and `outline`.
- **The gestures** — drag one node or the whole selection, pan with the middle button, zoom at
  the pointer, marquee-select, drag a wire from an output, lift an existing wire off an input
  and re-aim it, delete nodes or a wire, undo/redo, select all, frame all, escape. Every gesture
  records one command when it finishes, not one per frame.
- **The bounds** — an off-screen node is culled before any text is looked up; a still frame
  lays out no text at all (the cache is keyed by text, size and colour and capped at 1 024
  entries); the grid stops at 4 096 dots; the outer wire point list is the only per-wire
  allocation, because egui's `Shape::line` owns its points.
- **The Canvas screen** in the reference application — a sixth rail tab that draws the same
  session the Graph worksheet edits: the palette on the left, the canvas in the middle, the
  inspector and the outline on the right, and a status line with the counts and the last
  evaluation time. At 1 020 points or narrower it stacks: the canvas takes the width and the
  three panels become one chip-selected panel under it. The seed is nine nodes — two producers
  into a sum, a comparison that produces a `Bool`, fan-out from two outputs, two sinks — so
  every pin type and both wire directions are on screen, and each output prints its value
  (`= 5`, `= 10`). Live evaluation is on by default, and an edit from the canvas, the palette or
  the inspector all reach it; the duration is measured by the application because the crate
  never reads a clock.
- **The accessible path** — the outline is a focusable list of every node in the accesskit tree,
  the canvas announces its node and link counts and points at the outline, the palette creates
  nodes without a pointer, and the inspector edits a node's fields.
- **`xtask ci` builds `vn-graph` with `--no-default-features`** — the optionality of the
  document (and of `serde`) is compiled in the gate rather than asserted in prose.

### Changed

- The dependency law gains `vn-graph ← vn-ui::nodes`; [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md),
  [`docs/UI.md`](docs/UI.md) and [`docs/PLAN-NODES.md`](docs/PLAN-NODES.md) name the canvas and
  the document, and the plan records the two places the shipped canvas differs from the sketch.
- 65 tests in `vn-graph` (22 of them the document), 113 in `vn-ui` (72 of them the canvas);
  689 test results pass with `--workspace` in this checkout.

### Fixed

- **The reference application opens when its window lock cannot be taken.** `main` treated
  every `InstanceGuard` failure as "another copy is already running", so a lock file the session
  cannot create — a redirected profile, a folder policy, a sandboxed session — ended the process
  with exit code 0, no window, no message and no log line. A lock that is *held* still wakes the
  running copy and leaves; a lock that cannot be *taken* now logs the error, opens the window
  anyway, and carries a warning notice saying a second copy may open. The data folder's fallback
  note and a failed `Paths::ensure` are logged too, instead of being dropped.
- **A settings folder that refuses writes is a state, not an event.** `Paths::for_app` keeps the
  writability probe's answer in `Paths::read_only`, and `StoreError::is_read_only` tells a refused
  folder apart from one bad file. The application opens, says once that settings will last until
  the window closes, writes nothing that would fail, and puts the same sentence on the Settings
  page instead of raising a fresh error on every geometry change and preference edit.
- **A collapsed node draws one text.** The header used to draw the label and the kind beside it,
  and on a one-line header they overlap; the kind is now skipped when the node is collapsed, and
  on an expanded node when there is no room for both.
- **The canvas's text follows the theme, and is tested for it.** A pin label and a parameter row
  use the palette's `text_2` rather than the caption grey, so a node reads dark on a light card
  and light on a dark one; two tests assert the label and the secondary text clear 4.5:1 against
  the card in both modes, and that a light-mode label is near-black.
- **The document loads in one pass.** `Graph::insert_existing` copied the whole graph for every
  node, which is quadratic in the number of nodes; it now inserts, rolls a refused link back,
  and hands the graph back unchanged. A document's cycles are checked once with `Plan::build`
  instead of a path search per wire, and a port index past `u16::MAX` is refused rather than
  truncated onto port 0.
- **The canvas allocates less per frame.** The dragged gesture is updated in place instead of
  cloned every frame; the galley cache looks a label up by `&str` rather than building a key
  `String`; a drag that lands on the position a node already has no longer bumps the payload
  revision (which made a live page re-evaluate); and `History` keeps a command whose inverse is
  refused, instead of losing the edit it could not revert.
- `docs/PLAN-NODES.md` records the three gestures the canvas does not build (a right-click menu,
  a palette drag, a double-click to focus) rather than leaving the table implying they exist.

### Changed

- **The editor is in the log.** The graph session logs its seed, its structural edits and every
  evaluation under `vn_core_demo::graph`; the canvas page logs one line per gesture under
  `vn_core_demo::canvas` (`move · 9 nodes · 9 links · 1 selected`), and a parameter drag logs at
  debug so it cannot flood the page. The Log tab shows the canvas working while it works.

### Upgrading

`GraphError` gains `IdTaken(NodeId)` and `LinkIdTaken(LinkId)`, and `Params` gains `remove`.
Nothing else changed: the canvas is a new module, `vn-graph`'s document is a new module, and
every other item is additive. An application that matches `GraphError` exhaustively must add
the two variants; an application that shows `error.to_string()` needs no change. The document is
opt-in twice — the `file` feature (on by default) and a `GraphFile` the application chooses to
persist with its own `JsonFile`.

## 0.3.4 — the node engine and the worksheet

`vn-graph` learns what a node *does*: values, parameters, kinds, a plan and a bounded
evaluation. The reference application gains a Graph page that exercises all of it. The title
bar repair also retries across the first active frames, because a release build can reach the
caption before Windows has finished creating it.

### Added

- **`vn_graph::Value`** — `Bang`, `Bool`, `Int`, `Float`, `Text` (an `Arc<str>`) and `List`
  (an `Arc<[Value]>`), with the runtime type, checked conversions and a bounded display form.
- **`vn_graph::Params`** — a node's parameters, sorted by key, with `Graph::set_param` cutting
  text to `Limits::text_chars`.
- **`NodeSpec` and `NodeRegistry`** — node kinds as borrowed data: pin labels and types,
  unconnected-input defaults and parameter defaults, so an application can declare a palette
  and create nodes with `Graph::add_spec`.
- **`Plan`** — a deterministic topological order, built once per evaluation and refusing a
  cycle with the nodes that are in it.
- **`Evaluator`, `Env`, `ValueSink`, `Budget`, `Report` and `evaluate`** — the executor hands
  each node its inputs, records a failure without stopping independent branches, and counts
  every visited node against the budget. `Env` carries the application's clock as data; the
  graph never reads one.
- **The Graph page** in the reference application — add a kind, choose an output and an
  input, connect, edit a selected node's label and parameters, remove a wire, evaluate and
  read the report. It is the worksheet for the model; the canvas editor is the next layer.

### Changed

- `vn_ui::theme::refresh_window_theme` tells the native title bar on the first eight active
  frames instead of once. A dark window therefore opens with a dark caption even when the
  release build reaches the first frame before Windows has drawn it.

### Upgrading

None. The node engine and the Graph page are additive; the four downstream applications can
pin `v0.3.4` without changing a line.

## 0.3.3 — the chart, the window and the graph

The kit grows the two primitives three applications were drawing by hand, and the core gains
the headless graph its editor will edit. All three are additive: no existing item changed,
`WindowPrefs` is untouched, and the four downstream struct literals still compile.

### Added

- **`vn_ui::chart`** — `LineChart` over one or more `Series` of `Point`s, `BarChart` with
  optional category labels, and `Sparkline`, plus `ChartStyle` resolved from the theme.
  A line chart may fill its area, fix its range or draw without axes. The response reports
  the range and the number of points or bars actually drawn. Bounded at 4 096 points and 512
  bars, non-finite points skipped, a flat series padded rather than divided by zero.
- **`vn_shell::geometry`** — `WindowGeometry` (outer position, inner size, maximised and
  fullscreen flags) with `from_brand`, `from_viewport`, `sanitised` and `resolved`.
  `GeometryLimits` holds the minimum, the maximum and the grab margin; `resolved` clamps a
  window to a monitor rectangle, centres a missing position, raises a size below the minimum,
  and never panics on a non-finite value.
- **`WindowState`** — the last geometry the viewport reported, `observe` to record it,
  `apply` to send it back, and `center`, `maximize`, `fullscreen`, `restore`, `minimize` and
  `focus` as the window-control vocabulary. A maximised or fullscreen window keeps its
  restore size.
- **`GeometryPrefs`** — `window-geometry.json` through `JsonFile`, so a corrupt file is a
  sentence and the brand's default geometry rather than a window that does not open.
- **`launch::native_options_with_geometry`** — the viewport builder with a saved position,
  size and state. `native_options` is unchanged and still opens the brand's start size.
- **`vn-graph`** — the headless dataflow model: `NodeId`, `PinId` and `LinkId`, `Graph`,
  `Node`, `Pin`, `Link`, `PinType` and `Limits`. One wire per input and fan-out from an
  output; exact types, `Any` wildcards and the lossless `Int` → `Float`/`Number` widening;
  a wire that would close a cycle is refused with the path. The model is pure and
  deterministic (`BTreeMap`, insertion order), and every budget or id exhaustion is a typed
  error.
- **The reference application** draws a line chart, a bar chart and a sparkline from one
  deterministic series; saves and restores its window geometry; and offers Center, Maximize,
  Restore and Fullscreen in Settings.

### Changed

- The `vn-ui` and `vn-shell` crate docs, [`docs/UI.md`](docs/UI.md) and
  [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) name the chart and geometry vocabulary.
- The dependency law gains `vn-core ← vn-graph`, and `xtask` holds `vn-graph` to the same
  purity audit as the other parser-shaped crates.

### Upgrading

None. `vn_ui::chart` and `vn_shell::geometry` are new modules, `vn-graph` is a new crate, and
`WindowPrefs` is unchanged. An application opts into the window geometry by loading
`GeometryPrefs` and calling `native_options_with_geometry`.

## 0.3.2 — the proof release

The core's claims are now checks. Nothing in the public API changed; this release is about
the things a reader had to take on trust.

### Added

- **`deny.toml`** and a `cargo deny` workflow (advisories, licences, bans, sources), on the
  pull requests that touch a manifest and on demand. It found a real one on its first run:
  `webpki-root-certs` 1.0.9 trusted a distrusted emSign root (RUSTSEC-2026-0383), and the
  lock is now on 1.0.12. The seven `zip` advisories are open against a version this MSRV
  cannot replace; none is reachable — `vn_platform::archive` never calls `extract` or the
  stream reader, refuses symlinks and special modes, and accepts only Stored and Deflated,
  so the AES and legacy-decoder advisories cannot be reached either. The reasoning lives in
  `deny.toml` beside each ignore.
- **A `Quality` workflow** — the 1.95 MSRV and `cargo semver-checks` against the newest tag
  — on demand, and as a gate on a release tag rather than on every pull request.
- **`cargo xtask release-check <tag>`** and **`changelog-section <tag>`**: the version, the
  README pin and the changelog must agree with the tag, and the release body is now the
  changelog's own section instead of a paragraph typed beside it.
- **`cargo xtask notices` / `notices-check`** and a generated
  [`docs/THIRD-PARTY-NOTICES.md`](docs/THIRD-PARTY-NOTICES.md): 327 crates a release binary reaches at run time
  build, regenerated from `cargo tree` across the three targets and checked by the gate.
- **`benches/vocabulary.rs`** — `cargo bench -p vn-core` prints one line per class-F
  function (`elide`, `find`, `Window::push`), with no dependency and no harness.
- **The chrome is accessible.** Each rail row is a labelled button in the accessibility
  tree (`WidgetInfo::selected`), focusable with Tab, activated by Enter or Space, and drawn
  with a focus ring. A test reads the accesskit tree and asserts the labels, so a row that
  becomes a picture again fails the gate.

### Changed

- **No fuzz targets.** The parser crates keep the deterministic mutation harness that runs
  in the gate; a nightly libFuzzer workflow was considered and declined — the scheduled CI
  it needs is not wanted, and the harness catches the same bounded-parser class on every
  pull request.
- **The gate is three short jobs, one per platform.** `ci.yml` runs `cargo xtask ci` on
  Linux, Windows and macOS in parallel, and that command is now just fmt, clippy, the
  tests, the audits and the notices check. The release build and the docs moved to the
  release workflow, where they gate a tag instead of every review.

## 0.3.1 — the seams the ports left

The four ports proved the core was enough. They also left five seams that every
application had to work around, and this release closes them. Nothing here requires a
downstream change at `v0.3.0`: the alias keeps the old path, and the new doors are
additive.

### Added

- **`vn_ui::labels::Labels`** — the chrome's words (theme chip, dismiss, close, privacy,
  telemetry) as a `Copy` value. `Chrome::with_labels` draws a window in another language;
  `Chrome::new` keeps the suite's English.
- **`Chrome::set_screen`** — move to a screen without rebuilding the chrome.
- **`vn_ui::widgets::{ButtonKind, button_with, button_with_full}`** — primary, secondary,
  ghost and danger, with an optional icon; the four kinds three applications had drawn for
  themselves.
- **`modal::show_with`** — the same modal surface with the application's close chip.

### Changed

- **One `Tone`.** `vn_ui::widgets::Tone` is now `vn_core::notice::Tone`; `Tone::colours`
  became the free `vn_ui::widgets::colours(tone, &palette)`. A notice can drive a badge
  with no conversion, and the chrome's six-arm translation is gone.
- **The gate builds the documentation.** `cargo xtask ci` runs `cargo doc --workspace
  --no-deps` with `RUSTDOCFLAGS=-D warnings`, and the two broken intra-doc links it found
  are fixed. The `Theme` example is now a real doctest.

### Deprecated

- **`modal::show`** keeps its behaviour (the Portuguese close chip) and is deprecated;
  `show_with` is the door. The next pin bump turns the warning into a one-line change.

## 0.3.0 — the look is a value

The launcher pilot proved the kit could draw a second product, and it also showed the one
thing still missing: an application could not *hold* the theme. `Brand` named the accent,
the mark and the geometry, but the palette lived in the context behind free functions, the
spacing scale was not in the kit at all, and a page that wanted a type size reached for a
constant.

`vn_ui::theme::Theme` is the whole look as one `Copy` value — palette, type, spacing,
radii and geometry. `theme(ctx)` returns the one in force; `apply_theme(ctx, &theme)`
installs a customised one, and every widget reading `palette(ctx)` agrees with it.
`TypeScale` names sixteen roles (`Display` … `DialogTitle`) instead of exposing sizes,
`Spacing` is the 4-pixel scale, `Radii` is 4/6/10, and `Geometry` gained the rail's foot.
`apply(ctx, dark)` is unchanged and now builds the theme it applies.

Nothing in the theme allocates on the paint path: `Theme` is `Copy`, `theme(ctx)` is a
lookup in the context's temp store, and `TypeScale::font`/`strong` build a `FontId` whose
semibold family is cached in a `OnceLock` — a style is an `Arc` bump, not an allocation.

### Added

- **Fourteen icons** the launcher needed and the kit lacked: `Search`, `Refresh`, `Check`,
  `Alert`, `Package`, `ChevronRight`, `ChevronLeft`, `Close`, `Folder`, `Trash`, `Plus`,
  `Grid`, `Rows`, `Dot`. `Icon::ALL` lists every glyph, and a test draws each one.
- **Five generic widgets**: `icon_button`, `icon_toggle`, `search_field`, `separator`,
  `icon_label`. Each is drawn by a headless test at the minimum window size.
- **`Palette::tint`**, the one alpha helper, so a tinted fill is not re-derived per call
  site.

### Upgrading

- A `match` on `vn_ui::icons::Icon` in a downstream crate must handle the fourteen new
  variants.
- A struct literal of `Geometry` must name `rail_foot`; a `Brand` built from
  `Geometry::SPACIOUS` or `Geometry::COMPACT` needs no change.
- `theme::apply(ctx, dark)` still installs the brand's theme. A consumer that wants
  different numbers builds a `Theme` and calls `theme::apply_theme`.

## 0.2.3 — navigation is vocabulary

The launcher pilot could not implement `Screen` for its own `Tab`: the trait lived in
`vn-shell`, the type lives in `vnl-ui`, and Rust's orphan rule refuses an impl of a
foreign trait for a foreign type.

`Screen` names no window — an icon, three strings and `Copy + Eq` — so it moved to
`vn-ui`, and `vn-shell::screen` is now a re-export. The shell's API is unchanged; a
downstream application can finally implement the trait for its own enum without a
newtype.

## 0.2.2 — the release body

The launcher pilot reached `feed.rs` and found a gap: `vn_net::github::Release` carried
the tag, the title, the dates and the assets, but not GitHub's `body` — the notes a person
reads before installing. Every application that shows "what changed" would have fetched
and parsed the payload again.

`Release::notes` is now that field, capped at `MAX_NOTES_CHARS` (4 000) through
`vn_core::text::elide`, so one field cannot become the whole 4 MB document on a screen.
The wire field is GitHub's `body`; a missing body is `None`, as every other optional field
is.

## 0.2.1 — the brand is temp data

The launcher pilot found it on its first build: `vn-ui::theme::install` stored the `Brand`
with `insert_persisted`, and a consumer that enables eframe's `persistence` feature (for
its own settings) turns on egui's serde bound — `Brand` would have to derive `Serialize`,
which an external type cannot do. The brand is installed by `main` on every launch, before
anything is drawn, so there was nothing to persist in the first place; the palette beside
it was already temp data. `install`/`brand` now use `insert_temp`/`get_temp`.

No API change, no downstream code change. A 0.2.0 consumer without `persistence` is
unaffected; a consumer with it can now depend on the kit.

## 0.2.0 — the window and the log

Two things the suite could not do before: prove that a dark window opens with a dark
title bar, and follow its own modules while it runs.

### Added

- **`vn-core::log`** — the level, the record and the filter of a log line, as data.
  `Level` orders severity the way a filter reads it; `Record` is the owned line;
  `parse_line` reads the text format back into a borrowed `Line` with no allocation;
  `Filter`/`Directive` take `RUST_LOG`-shaped `target=level` rules, the longest matching
  target wins at a `::` boundary, and a bad token is reported through `Problems` and
  skipped. `time::format_unix_millis` and `store::now_unix_millis` carry the millisecond.
- **`vn-platform::log` v2** — a writer thread behind a bounded queue (`try_send`; a full
  queue drops and counts, it never waits), per-module directives, text or JSONL,
  rotation at 8 MiB with `keep` copies, a panic hook that writes one `ERROR` under
  `panic`, `flush`, and `tail(path, offset)` that returns only complete new lines and
  reports a truncated or rotated file as `reset`. `init` keeps its signature and honours
  `RUST_LOG`; `init_with` takes the whole `LogConfig`.
- **`vn-shell::logs::Logs`** — the live view: a bounded `Window` of 5 000 records, drained
  with `try_recv`, filtered by a level floor, a module prefix and a folded search (the
  same `acao` → `ação` rule as every list), with follow, pause, newest-first, clear and
  reveal. The demo's Log page now shows the real log, not a hand-pushed list.
- [`docs/LOG.md`](docs/LOG.md) — the format, the writer, the directives, the limits, what
  not to log, and how to follow a file from a terminal.

### Fixed

- **The dark window opens with a dark title bar, and the first frame is tested.** The
  `SetTheme` command egui sends with frame zero reaches the title but not the caption on
  Windows; `vn-ui::theme::refresh_window_theme` sends it once more on the first focused
  frame, and the tests now assert that sequence (nothing on frame zero, one command on the
  first focused frame, nothing after) and that the chrome's top bar paints the palette's
  `surface` on its first frame in both modes.
- **A new profile opens dark.** `WindowPrefs`'s default is the suite's dark window, not
  the light one the template happened to inherit; a light choice is persisted and read
  back.

### Upgrading

- `vn_platform::log::init` still returns a `LogHandle` and still takes
  `(app, log_dir, default_level)`. An application now **keeps the handle alive for the
  life of the window** (it owns the writer) and may take records with `drain(max)`.
- `WindowPrefs::default().dark` is `true`. An application that wrote its own default must
  write `dark: false` explicitly if it wants light on a new profile.
- `vn_shell::Chrome` is unchanged. A window that wants the Log page builds
  `vn_shell::logs::Logs::new(handle)` and calls `show(ui)` in its page callback.

## 0.1.7 — wave four, one meaning per word

The two applications that let a person write rules in a file — vn-finance's tax conditions and
ranger's security packs — have been speaking different languages with the same words. This wave
gives them one, and finishes the small pieces around it.

### Added

- **`vn-core::compare`** — `Op`, `Value`, `Kind` and `Rule`, with the two differences between the
  rules made explicit instead of accidental: `Case` (exact or ASCII-folded) and `Missing` (what
  an absent field does). `eq` is exact and folding is a policy, `Kind` refuses `gt` on a path and
  `prefix` on a port at load time, `Glob` delegates to `vn-core::glob`, and `under` is the
  normalising directory check: separators unified, case folded, trailing slash stripped and the
  boundary required, so `/tmpfoo` is not under `/tmp`.
- **`vn-core::lines`** — a record-per-line reader generic over the caller's parser. Complete
  records are kept, a corrupt middle line is reported with its number through `Problems`, and a
  final line that is unterminated *and* unparseable is reported as a torn tail, because a crash
  and a defect are different facts. No JSON dependency: the format is the closure.
- **`vn-core::hex`** — lowercase `encode` and `decode`, `is_hex` with the even-length check, and
  `short(digest, n)`: the name a digest makes, which is the safe-name primitive ranger and
  finance each wrote separately. The length stays the application's policy; the alphabet and the
  guarantee — only `[0-9a-f]`, so no separator, dot or drive letter — are shared.
- **`vn-binary::import_hash`** — the import hash beside the header facts that produce it: SHA-256
  over each lowercased import name in header order, NUL-separated. `Structure` now keeps the
  names (`import_names`, capped by `Limits`), and a file that imports nothing has no hash.

## 0.1.6 — wave three, the honest parser

Wave two moved the code a frame runs. Wave three is the code that reads bytes nobody trusts:
the first two modules are the vocabulary a partial parser needs — a bounded report of what it
could not use, and the timestamp parser the suite has written twice.

### Added

- **`vn-core::report`** — `Problems`, a bounded and deduplicated list of what a parser could not
  use. Past its capacity it counts instead of allocating (`dropped`, `is_truncated`), the same
  gap reported five hundred times is stored once, and `Display` joins the sentences for a log
  line. `vn-pdf`'s typed `Problem`, ranger's prose `notes` and the launcher's silent skip were
  three answers to one question.
- **`vn-core::time::parse_iso`** — ISO-8601 into `DateParts`, with the offset kept as written
  instead of folded into the fields; `DateParts::to_unix` applies it, and `is_valid_civil`
  answers the strict question the parse deliberately does not. Accepts a date with no time, a
  space instead of `T`, a fractional part, `±HH:MM` and a leap second; refuses anything else
  rather than guessing. The finance reader (date only) and the launcher reader (instant, with
  offsets) were two shapes of one function.
- **`vn-core::glob`** — `*` and `?` over the whole text, case-insensitive over ASCII, matched by
  the two-pointer algorithm so a pattern full of stars cannot backtrack exponentially. It walks
  byte offsets one character at a time, so it allocates nothing, and a star crosses a path
  separator by contract — it is a matcher over text, not a walker over a tree.
- **`vn-signature`** — a new crate for body signatures: `Pattern::compile` reads the hex
  vocabulary (`??`, `{n}`, `{n-m}`, `{n-}`, `*`, `(aa|bb)`) under a `Limits` and refuses the rest
  with the byte offset that caused it; `find` matches under a `Budget`, so a hostile pattern
  ends instead of hanging; `parse_line` reads one `.ndb` line into a `Signature`, and
  `parse_library` keeps the good lines while reporting every bad one through `vn_core::Problems`.

- **`vn-binary`** — a new crate for the shape of an executable: `read` returns the container
  format, the machine, 32 or 64 bits, the entry point, the sections with their writable and
  executable flags, how many are both, the import count, the highest section entropy and any
  bytes appended after the last section. Parsing is `object`; this crate is the bounded summary,
  with `Limits` on sections, imports, name length and the bytes read for entropy.

## 0.1.5 — the real-time-safe core, wave two

`docs/UPSTREAM-CANDIDATES.md` is now about what the core should *be*, not only what the
applications need: a module is admitted when two applications need it, its interface names no
domain type, and it is placed in a class that states what it may allocate and what bounds its
work. The whole wave is in this release — seven modules of vocabulary, no dependency, no clock,
no thread and no lock.

### Added

- **`vn-core::text`** — `elide` and `elide_middle` cut on a character boundary and never leave
  a zero-width joiner dangling or an ellipsis wearing a combining mark; `one_line` flattens
  structure; `safe` removes the bidi and zero-width characters that make a path display as a
  different file type; `shorten_path` writes a path under the person's home with `~` and
  refuses a sibling that shares the prefix. Every one returns `Cow::Borrowed` when there is
  nothing to change, so a table that draws forty rows a frame allocates nothing.
- **`xtask audit`** — a seventh check, `vocabulary`: `vn-core` may not name the clock, a
  thread, a lock or a hash map. A timestamp is a parameter, nothing in the vocabulary is
  shared between threads, and output order comes from `Ord`.
- **`vn-core::search`** — `Query`, `find`, `fold` and `Hit`. A query is folded once
  (case plus the Portuguese diacritics) and the scan is Knuth–Morris–Pratt over folded
  characters, so `acao` finds `Ação` and a four-thousand-character haystack costs one pass.
  The hit is a byte range into the original string, ready to highlight. `unicode-normalization`
  is deliberately not a dependency: the table is written out.
- **`vn-core::color`** — `Rgb`, a `Copy` value of three bytes: `parse` (with the ASCII guard
  that stops a slice inside `#€€`), relative luminance, the WCAG contrast ratio, the ink that
  wins, and a mix for a hover state. `Display` writes `#rrggbb` without allocating.
- **`vn-core::time::Age`** — a distance in words as a *type*: `AgeUnit` is the bucket a window
  localises, `Display` is the English one a log prints. `between(now, then)` takes `(now,
  then)`, saturates at the extremes of `i64`, reads forwards for a future timestamp, and treats
  a `then` of 0 as "never recorded" rather than 1970. Thirty-day months and 365-day years mean
  a 360-day age reads "12 months ago" — the two copies it replaces disagreed, and one printed
  "0 years ago".
- **`vn-core::time::Elapsed`** — milliseconds to `340 ms`, `1.4 s`, `4m 05s`, `1h 30m`,
  `2d 06h`, because the applications measure `elapsed_ms` and a whole-second duration reports a
  340 ms scan as "0s".
- **`vn-core::window`** — `Window<T>` holds the last *N* samples in one allocation made in
  `new` and never grown (`push` returns what it evicted); `mean`, `max` and `min` come from the
  crate's own `Sample` trait, so a `u64` byte counter is a sample and a `usize` is not. `Ema`
  is one number that follows a series and ignores a non-finite reading instead of being
  poisoned by it. `Rate` turns a counter and the caller's elapsed milliseconds into a per-second
  figure, re-basing rather than reporting a negative speed when a transfer restarts.
- **`vn-core::diff`** — `diff_by` merges two lists sorted by the caller's key, so it needs no
  hash map, no second pass and no allocation of its own. `Change<K>` carries an index into
  `before` and `after`, so a caller reads the item it already owns instead of cloning it into
  the result. Unsorted or repeated keys are a typed error naming the side, returned before
  anything is written; `cap` stops a busy machine building ten thousand rows and
  `DiffReport::truncated` says that it did.
- **`vn-core::csv`** — `write_row` writes RFC 4180 and neutralises a cell a spreadsheet would
  evaluate: `=`, `+`, `@`, tab and return always, and a leading `-` unless what follows is a
  plain number, so `-3.50` stays a number while `-2+3` does not become a formula. The policy is
  a parameter — `Neutralise` by default, `Refuse` for a caller that would rather fail with the
  column named. `parse` is bounded by bytes and rows and returns `Cow` cells borrowed from the
  input wherever the field had no `""` escape.

### Docs

- **`SECURITY.md`** gains the frame ↔ core trust boundary, the display-sanitisation and CSV
  injection attacks, the real-time-safety property, and two honest limits: it does not rewrite
  what it stores and it does not make a spreadsheet safe.
- **`docs/UPSTREAM-CANDIDATES.md`** is rewritten as wave two, with the three classes, the
  seven-candidate shortlist, and the four candidates considered and refused.

## 0.1.4 — the desktop modules and the proof

`vn-pdf` gets its proof — a deterministic fuzz harness that runs in the gate and a
`cargo-fuzz` target for a deeper run — and `vn-platform` gets the pieces every desktop
application was rewriting: autostart, PATH detection, a polling watch and a git client.

### Added

- **`vn-pdf` P4** — 2,000 PRNG-mutated documents per gate run from a synthesized corpus,
  each refused with a typed error or returned within its `Limits`; a `cargo-fuzz` target in
  `crates/vn-pdf/fuzz` (its own workspace, not built by the gate).
- **`vn-platform::autostart`** — a LaunchAgent plist, a Linux `.desktop` entry and a
  Windows Startup `.cmd`, built without I/O (all three tested on every platform), installed
  atomically in a folder the caller owns, removed by name.
- **`vn-platform::detect`** — a PATH lookup that searches absolute entries only, tries
  `PATHEXT` on Windows, and refuses a name with a path separator.
- **`vn-platform::watch`** — a polling snapshot and diff over the shared walk, with a
  truncated or cancelled scan never claiming a removal.
- **`vn-platform::git`** — `status`, `pull` and `clone` as argv, with `.git` required,
  credentials in a URL refused, a destination that must not exist, and a deadline and cap
  on every call.
- **`vn-platform::elevation`** — whether the process is elevated, from `/proc/self/status`
  on Linux, `id -u` on other Unix and `whoami`'s integrity SID on Windows; cached, and it
  never raises a prompt.
- **`vn-platform::power`** — one battery reading (sysfs, `pmset`, or a literal CIM query),
  behind a 30 s cache; `None` on a machine without a battery, which is not an error.

## 0.1.3 — the document and Docker modules

`vn-pdf` grew from a bounded P1 reader into the layout modern producers write (P2) and the
font encodings that make their text readable (P3); `vn-docker` adds the suite's first
validated Docker client, with an executor that cannot hang a window or flood it.

### Added

- **`vn-pdf` P2** — object streams (`/ObjStm`), cross-reference streams, `/Prev` chains and
  indirect `/Length`: a document whose catalog and page tree are compressed is now read
  whole. Objects are ordered by the file position of their definition, so an incremental
  update wins over the version it replaces, and the object scan no longer looks for headers
  inside a stream's bytes.
- **`vn-pdf` P3** — font encodings: a one-byte font is read through its declared
  `/Encoding` (WinAnsi, MacRoman or Adobe Standard) and its `/Differences` array, with glyph
  names including `uniXXXX`/`uXXXX` escapes. A code the array defines but the reader does
  not recognise is dropped, not decoded as the base encoding's byte.
- **`vn-pdf` tests** — seven fixtures for the modern layouts (an object stream behind an xref
  stream, metadata in the xref dictionary, a `/Prev` chain and cycle, a lying `/N`, a
  top-level update, an indirect `/Length`) and eight for the encodings.
- **`vn-docker`** — Docker as data: validated container and image identifiers, one argv per
  allowed operation, and total parsers for `docker ps --format json` and `docker inspect`.
  No `run`, `exec`, `prune`, `cp`, volume or network operation, and no shell.
- **`vn-platform::docker`** — the executor: one argv through the runner with a deadline and
  a per-stream cap; a permission error becomes a sentence, not an elevation. `capture_with`
  in `vn-platform::runner` is the bounded capture both use.

### Changed

- `Problem::ObjectStreams` became `Problem::ObjectStream(u32)`: an object stream that
  cannot be read is named by its object number, and a document whose object streams read
  whole no longer reports a problem at all.

## 0.1.2 — the PDF reader

The first document crate: `vn-pdf` P1, a bounded reader that closes the decompression-bomb
defect the finance parser carried, and the milestone record brought up to date.

### Added

- **`vn-pdf`** — the P1 bounded PDF text reader: the object graph, the page tree with
  inherited resources and media boxes, `FlateDecode` through `miniz_oxide`'s **bounded**
  inflate, `/ToUnicode` and cp1252, content operators into positioned runs, and
  `layout::rows`. Every budget is a `Limits` field; crossing one that protects the process
  is `PdfError::LimitExceeded`, and a partial document carries a `Problem` per gap.
- **`xtask audit`** — `vn-pdf` joins the pure crates the layer audit checks, and the CI
  cross-platform type check covers it.
- **`vn-pdf` example** — `cargo run -p vn-pdf --example text -- file.pdf` prints the pages
  of a document.

### Fixed

- The PDF reader no longer inflates without a limit, which was the decompression-bomb
  defect in the finance parser this crate grew out of (`docs/UPSTREAM-CANDIDATES.md` §2).

## 0.1.1 — the file modules

The first release after the extraction: the two **do first** upstream candidates, built
with their refusal lists and their budgets.

### Added

- **`vn-platform::walk`** — a folder walk with a depth cap, an entry cap and cancellation;
  deterministic name order; symlinks recorded and followed only inside the root; devices
  never yielded; a permission error is a recorded skip, not a failed walk.
- **`vn-platform::archive`** — `unpack_zip` with `ArchiveLimits`: absolute paths, `..`, drive
  letters, Windows device names, symlinks, duplicates and case collisions refused; entry,
  total and ratio budgets enforced against the bytes that arrive; extraction staged beside
  the destination and renamed when complete.
- **`vn-net::download`** — a part file, a streaming SHA-256, an optional digest check and
  the rename that makes the file appear; `install_zip` is the same pipeline ending in an
  unpack.
- **`vn-platform::hash::Hasher`** — the streaming digest a download needs, public.
- **`vn-core-demo`** — the Tasks page walks the data folder on the job board, so the walk's
  cancellation and reporting are exercised by the reference application.
- **`zip` 8.6** with default features off: a deflate reader and its pure-Rust backend
  (three packages in `Cargo.lock`).

### Fixed

- `vn-platform` now declares `log`'s `std` feature, which it needs for
  `log::set_boxed_logger`. A workspace build had been enabling it through `eframe`'s graph,
  so a narrow `cargo test -p vn-platform` did not compile.

### Upgrading

Nothing is required: the new modules are additive, and no existing contract changed.

## 0.1.0 — the first shared core

The foundation, extracted from the four applications after a file-level survey (see
`docs/PLAN.md`): two of them shared a `widgets.rs` at 98 % line similarity and a `theme.rs`
at 93 %, and all four reimplemented the same platform plumbing.

### Added

- **`vn-core`** — civil time, human sizes, `Load`, the job vocabulary, notices, log-line
  classification, debounce, seeded schedule, `Os`/`Arch`/`Target`, release tags.
- **`vn-platform`** — the folder policy, atomic `JsonFile`, the single-instance guard with
  wake/stop, the process-group runner, the URL/path opener, streaming SHA-256 with a cache,
  and the one logger.
- **`vn-net`** — a bounded HTTP `GET`/`POST` with the platform certificate verifier, a TTL
  response cache, GitHub releases as data (with the one asset that names a target), a
  typed local **Ollama** client, and connectivity facts. Deliberately a separate crate so
  a no-network application keeps its lockfile audit meaningful.
- **`vn-sys`** — one snapshot of the machine (OS, architecture, hostname, cores, memory,
  uptime), separate from `vn-platform` so `sysinfo` is compiled only when it is used.
- **`vn-ui`** — `Brand`/`Accent`/`Mark`/`Geometry`, the 30-token palette in two modes with
  WCAG tests, the widget vocabulary, painter-drawn icons, embedded Inter and JetBrains
  Mono, the modal surface, and the suite crystal with its rasterised window icon.
- **`vn-shell`** — `AppMeta`, `Screen`, `Chrome`, `View`, `Jobs`, `Prefs`, and the launch
  sequence. Generic over an application's screens and actions; the only `eframe` dependency.
- **`vn-ui-test`** — the headless egui harness, replacing four hand-rolled ones.
- **`apps/vn-core-demo`** — the reference application and the template: four screens, a job
  board, a notice, a preferences file, a brand.
- **`xtask`** — `ci`, `fmt`, `fmt-fix`, `lint`, `test`, `doc`, `audit`, `dist`, `version`,
  with four audits: no unsafe, no side effects in the pure crates, no socket in the
  application graph, no mojibake.
- **CI and release** — one fast Linux gate with cross-platform type-checking (cold 5m17s,
  warm 59s), and **one universal archive** per tag: the tagged source tree with `run.sh`
  and `run.bat`, because a native executable cannot be built once and run on three
  operating systems.
- **`docs/MODULES.md`** — the downstream module survey: what lives here, what is next, and
  what stays a product decision.

### Streamlined

- **`vn-core` has no dependencies.** The four applications import its vocabulary; none of
  them should inherit a serialisation or transport crate with it.
- **`vn-ui` depends only on `egui`** — it never needed `vn-core`.
- **`vn-platform` implements its own logger and folder resolution** on `log` and the
  standard library. `env_logger` and `directories` are gone, which removes their transitive
  trees (`anstream`, `anstyle`, `dirs-sys`, …) and makes the policy readable in one file.
- The logger rotates at 8 MiB, keeping one previous file, so a long-running window cannot
  fill a disk.
- **A sixth audit** fails when a crate declares a dependency its source never names. There
  are 29 direct dependencies in the workspace, and every one is used.

### Fixed while extracting

These are real defects found in the copies the extraction replaced:

- A file lock refused by another process was treated as **acquired**, because
  `try_lock_exclusive` reports "held" as `Ok(false)` rather than as an error.
- A job board that pushed the row in `spawn` *and* on the `Started` event drew every job
  twice.
- The title-bar palette repair was keyed to an application-specific context id and a
  `cfg!(windows)`-free comment; it is now one shared id and one message per window.
- `widgets.rs` carried a Portuguese literal ("fechar") in a supposedly domain-free file;
  the strings are parameters now.

### Upgrading

This is the first release; there is nothing to upgrade from. The per-application migration
record lives in git history and [`docs/UPSTREAM-CANDIDATES.md`](docs/UPSTREAM-CANDIDATES.md) §12.
