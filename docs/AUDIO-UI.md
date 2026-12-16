# Audio page — the Synth surface, Signal & mixer and analysis

The Audio page has three tabs in 0.5.2: the
Helm-shaped **Synth** surface, the existing **Signal & mixer** page, and a compact
**Analysis** page with a live spectrum. 0.5.0 shipped the Signal & mixer and Analysis tabs;
the Synth tab has grown from the H1 slice into the H2/H3 surface, H4 input and per-voice
analysis over the same prepared graph. This note records what is actually implemented and what
is still open; plugin hosting is deferred.

The older two-tab mockup is [`mockups/audio-studio.html`](mockups/audio-studio.html); the
current Synth design reference is [`mockups/audio-helm.html`](mockups/audio-helm.html)
(described below). Values in the sheets are illustrative; no hardware row is claimed.

![Audio page, Signal tab, dark](mockups/audio-studio.png)

![Audio page, Analysis tab](mockups/audio-studio-analysis.png)

Light render: [`mockups/audio-studio-light.png`](mockups/audio-studio-light.png).

The shipped window, captured from the reference application on Windows at the default size:

![Audio page, Signal tab, shipped window](screenshots/audio-signal.png)

![Audio page, Analysis tab with a live spectrum, shipped window](screenshots/audio-analysis.png)

The second capture was made while the output was open and the test signal was sounding. The
dropped-frame count is the page's honest measurement of the tap; it is not hidden or reset for
the screenshot.

## What is implemented

| Piece | Implementation | Status |
| --- | --- | --- |
| Three-tab Audio page | `apps/vn-core-demo`: `AudioTab`, three `Role::Tab` buttons with the mockup's two-line kickers and raised active tab, the Synth surface first, the existing Signal & mixer page second and the analysis view third | Implemented on `dev` |
| Synth surface (H1 + H2 + H3 + H4 input + Analysis) | `vn_ui::audio` widgets (Knob, WaveView, FilterResponseView, EnvelopeView, EnvelopeEditor, LfoView, ScopeView, StepSequencerEditor, StepSequencerView, ModMatrixView, ModMeterView, VoiceMeter, KeyboardView) with pure previews from `vn-audio`; the keyboard drives a prepared 32-voice allocator (live limit 1–32, default 16) over the Synth plan, two shared LFOs plus one per-voice LFO, three envelopes, the nineteen-row matrix, the five-node effects chain and the tempo-synced step sequencer are live. Each LFO, the step sequencer, arpeggiator, delay and stutter have Seconds/Tempo/Dotted/Triplets selectors, and the LFO/step/arp controls include free-rate and retrigger choices. Oscillator, envelope, per-voice filter, feedback and effects controls broadcast to every voice; source chips highlight matrix rows; live source meters read `ModulationReadback`; the keyboard carries channel aftertouch, pitch bend and bend range; the arpeggiator schedules held notes; a versioned patch strip saves and loads the controls; a MIDI input selector opens an operating-system port through the worker; a MIDI/MPE byte field routes through the same parser and channel router; a Voice · Analysis card traces the selected voice's amplitude/filter/modulation envelopes; and the Voice · Dynamics card sits beside the narrower keyboard row. No hardware MIDI capture is part of the page tests | Implemented on `dev` |
| Summary rows and layout | The engine facts are four one-line rows inside one compact card (device, rate/block, declared latency, graph or drops), with the supporting sentence on hover; the header's live rate/channel/buffer/state chips, the signal lane, the voice and level columns, and the filter/prepared-graph/diagnostic cards below | Implemented |
| Bounded output tap | `vn-audio-io`: `Output::start_with_tap`, `Output::start` remains the no-tap form, `OutputTapHandle` drains planar frames; the callback copies sanitized engine output into an SPSC ring and never runs an FFT | Implemented |
| Spectrum calculation | `vn-audio-analysis`: `SpectrumAnalyzer`, selectable 512/1024/2048/4096-frame power-of-two window, periodic Hann window, 0/50/75/90% per-window power smoothing, preallocated `rustfft` plan and scratch, dBFS bins, peak, no allocation in `push` | Implemented |
| Spectrum graphic | `vn-ui::chart::SpectrumChart` (and the `spectrum` helper): log-frequency axis, dBFS grid, bucket-maximum sampling, optional peak marker and label, edge-safe axis labels, bounded points and a no-data state | Implemented |
| Live UI path | The worker opens the output with the tap; `AudioUi` drains at most `SPECTRUM_DRAIN_FRAMES` per UI frame and feeds one analyzer per engine channel. The analysis tab selects L/R, the window and the smoothing; switching channels reuses the already-analyzed data. It exposes `spectrum_bins`, `spectrum_bin_hz`, `spectrum_peak`, `spectrum_windows` and `spectrum_dropped_frames` | Implemented |
| Spectrum in the second tab | The analysis tab draws the compact channel/window/smoothing controls, the chart with its peak label, the dropped-frame count and honesty chips, the device/rate/latency/drops cards, the session summary, latency/clock, spectrum-path and claim cards, then diagnostics | Implemented |

The renderer is deliberately outside the engine: `vn-audio` still has no FFT, no analysis
scratch and no tap logic. The device callback's extra work is a bounded copy into the ring;
the analysis adapter is on the control side.

## Limits and honest statements

- Both engine output channels are analyzed; the selector shows **L or R**. There is no Mid/Side
  or dual-trace view. The tap is after the graph and before device sample conversion.
- The analysis window is selectable among **512, 1024, 2048 and 4096 frames**, always with a
  periodic Hann window. At 48 kHz the default 1024-frame window is 46.9 Hz per bin.
- Smoothing is a deterministic per-window power average: **off, 50%, 75% or 90%**. The first
  window after changing the factor is unsmoothed; the factor is not a visual decay tied to the
  UI frame rate.
- The chart's frequency axis defaults to **20 Hz–20 kHz** and dB range to **-120..0 dBFS**.
  It displays one completed window; it is not a calibrated laboratory measurement and makes no
  hardware claim.
- The tap ring is bounded and a full ring drops frames. The UI shows the dropped count; it
  does not hide a gap.
- The second tab shows an honest session summary of the path the demo actually runs (test
  signal → prepared graph → analysis tap → device), not the mockup's file → rate adapter chain.
  The reference application still has no file/rate/session playback surface, so no fabricated
  session is drawn. The session/rate/file adapters remain library and test surfaces.
- The spectrum is computed from the output tap, not from an offline copy of the source
  settings. It reflects what the running engine actually produced.
- The modulation matrix's source/target pairs are fixed at build; only the signed depths are
  live. Source chips select a source for highlighting, and the meters show a block-rate
  control-side readback of the last values, not a per-sample trace. There is no destination
  modulation overlay yet.
- The effects chain is the master tail after the DC blocker, in the order distortion, delay,
  reverb, formant, stutter. Its algorithms are Helm-shaped and the formant/stutter placement
  differs from Helm's per-voice placement; delay and stutter expose
  Seconds/Tempo/Dotted/Triplets selectors that map the shared BPM to the node's units. The five
  nodes start bypassed.
- Channel aftertouch and pitch bend are page controls: they go to every sounding voice and
  become the value applied to the next note-on. The pitch-bend range is `0..48` semitones. The
  page routes MIDI 1.0 bytes through a pure parser; channel 1 is channel-wide and channels
  2–16 address the voice holding that channel's note. The MIDI input selector lists the
  machine's ports and opens one on the worker; its bytes reach the same parser on the frame.
  MPE timbre/zone configuration is not implemented, and a hardware MIDI capture is not part of
  the page tests.
- The arpeggiator's clock is a control-side lookahead scheduler that emits ordinary scheduled
  events; the step sequencer runs at sample rate inside the graph. A stalled page can delay an
  arpeggiator note.
- The patch strip stores the Synth controls as a versioned JSON `SynthPatch` in the
  application data folder. It is not Helm's patch format and does not persist audio state or
  host parameters.
- The Voice · Analysis card samples the selected voice's amplitude, filter and modulation
  envelope readback once per UI frame and keeps 96 samples on the control side. It is a
  block-rate envelope history, not a per-sample waveform, and the amplitude-envelope slot is
  analysis-only rather than a matrix source. No per-voice waveform or per-voice LFO trace is
  drawn by this revision.
- The keyboard is 4 octaves in the right-hand card of the Voice · Dynamics / Keyboard row; it is
  not a full-width bottom bar. The knob view reserves 8 logical pixels above the knob circle so
  a knob row no longer touches the display above it.

## Tests

- `vn-audio-analysis`: bin-centred sine frequency/amplitude, two-tone and DC calibration,
  silence floor, streamed-window parity, multiple windows, window sizes, power smoothing,
  reset, no-allocation `push` (including the smoothed path), malformed configurations and
  non-finite input.
- `vn-audio-io`: tap ring whole-frame drops, stereo frame order, sanitization, bad shapes,
  zero-frame refusal and a callback test that taps the rendered output under the allocation
  guard.
- `vn-ui`: spectrum chart axes/bins, peak marker and label, long-series cap, non-finite bins,
  empty/malformed no-data state; the keyboard's paint and press/release note events.
- `vn-core-demo`: all three tabs draw without a device, the analysis tab does not duplicate the
  signal controls, the L/R selector switches analyzers and the selected window/smoothing are
  shown. The Synth tab's live controls, effects card, feedback transpose/tune, aftertouch knob,
  two shared LFOs plus the per-voice LFO, the nineteen-row matrix with source chips and meters,
  the three envelope editors, the prepared 32-voice allocator with a live 1–32 polyphony limit and
  sustain/mono/off handling, the
  prepared synth render, the header chips, the narrow-width fit of the two engine tabs, the
  MIDI byte parser, the step editor, the patch round-trip, the selected-voice envelope history
  and the current audio-page cards and controls are covered headlessly. The patch bank has its
  own host tests with a temporary data folder.

## Still open

1. **A3 hardware evidence:** real device rows, the real input callback guard and the 24-hour
   soak are still the honest gaps; this UI is not a hardware test.
2. **Mid/Side or dual-trace:** the page now selects L or R, but a Mid/Side mode or two
   simultaneous traces is not implemented.
3. **Window and smoothing depth:** the controls exist, but zero-padding, overlapping analysis
   windows, a different window shape and a calibrated measurement recipe are not implemented.
   The selected settings are per current session, not persisted.
4. **Session/codec surface:** the mockup's file → rate → engine → device chain and codec
   matrix are not in the page because the demo does not yet play files through a session. The
   session summary drawn now names the path that actually runs.
5. **Real-window review:** the headless tests prove text, draw paths and narrow-width fit, and
   the dark-theme captures were taken from the running Windows window; pixel/visual-regression
   review and other platforms remain open.
6. **Sample corpus and more codecs:** still deferred; they are content work, not spectrum
   work.
7. **Modulation routing edits and destination overlays:** source/target pairs are fixed at
   build, source chips only highlight rows, and the destination-slider overlay and per-voice
   waveform/LFO views remain H5 work. The selected-voice envelope trace is delivered; the step
   sequencer, arpeggiator and patch bank are delivered. A hardware MIDI capture and the A5
   sample-accurate transport remain open; plugin hosting is deferred.

## Synth tab (H1 complete; H2 complete; H3 complete; H4 input; Analysis delivered)

The Synth tab runs its own prepared polyphonic plan, separate from the Signal & mixer test
graph. It has an oscillator card (two oscillators with waveform, transpose, tune,
unison/detune/spread, harmonize and level, bidirectional cross mod, sub waveform/octave/shuffle
and noise level, plus sync, feedback amount with feedback transpose/tune, saturation, pulse
width and portamento), an amplitude envelope card, a per-voice filter card, an output card with
the bounded output-tap scope and voice/peak meter, a five-node effects card, two live
shared-LFO cards plus a per-voice LFO card, the nineteen-row modulation matrix with live signed
depths, source-selection chips, row highlights and live source meters, filter and modulation
envelope cards, a Voice · Analysis card with a voice selector and amplitude/filter/modulation
envelope histories, an editable step sequencer card, an arpeggiator card, a patch strip and a
bottom Voice · Dynamics / Keyboard row. The bottom row splits 50/50: Voice · Dynamics on the
left and the keyboard on the right, so the keyboard no longer spans the full page. The keyboard
card carries a Hold latch in its toolbar (it shares the sustain state; releasing a key while
Hold is on keeps that note sounding until the latch is cleared), a playable four-octave
keyboard, channel aftertouch, pitch bend, bend range, a MIDI input selector and a MIDI/MPE byte
injector; the Voice · Dynamics card carries the allocator mode, portamento, velocity, aftertouch,
bend, the sustain pedal and all-notes-off controls. The four
mixer levels (osc 1, osc 2, sub, noise) are the live
level knobs in the oscillator card; the mixer is integrated in `OscStack`, not a separate node.
The filter card exposes the 12/24 dB and shelf types, pass blend, shelf gain, drive, keytrack
and envelope depth; all three envelopes expose delay, hold, curve and draggable ADSR handles.
The effects card exposes Distortion, Delay, Reverb, Formant and Stutter switches and controls;
their nodes are in the Synth graph after the DC blocker and start bypassed. The keyboard feeds
a prepared 32-voice `VoiceAllocator`; its active limit is the Voice · Dynamics Polyphony
control (1–32, default 16), its assignments become scheduled gate and frequency events through
the voice atlas, and the aftertouch and pitch-bend controls send channel values to every
sounding voice. Voice · Dynamics also carries the global velocity track and the Off/Auto/On
portamento type. The step sequencer card edits a signed 32-step pattern, exposes tempo,
Seconds/Tempo/Dotted/Triplets sync, a free rate or synced division, smoothing and retrigger,
highlights the live step position, and feeds matrix row 19. The arpeggiator owns held keyboard
notes while enabled and has its own sync/tempo/free-rate and retrigger selectors. The effects
card adds sync/tempo selectors to delay time, stutter repeat and stutter resample. The LFO
cards add per-LFO sync/tempo and mono-LFO retrigger choices. The patch strip saves and loads the
Synth controls through the local JSON bank.
Selecting Synth or Signal & mixer installs that tab's prepared plan at the next block boundary;
the Analysis tab keeps whichever graph is already running.

The visualisation inventory, the pure-Rust custom widget plan and the H0–H5 roadmap are in
[`AUDIO-HELM.md`](AUDIO-HELM.md); the current design reference is
[`mockups/audio-helm.html`](mockups/audio-helm.html). The remaining engine and adapter gaps
behind the page stay tracked in [`AUDIO-SYNTH.md`](AUDIO-SYNTH.md).

## Related

- [`AUDIO.md`](AUDIO.md) — the engine contract and the existing A2 Audio page.
- [`AUDIO-SYNTH.md`](AUDIO-SYNTH.md) — the Helm comparison and the synthesizer-core plan.
- [`AUDIO-HELM.md`](AUDIO-HELM.md) — the Helm front-end study, visualisations and widget plan.
- [`AUDIO-A3.md`](AUDIO-A3.md) — the device runbook and open hardware rows.
- [`AUDIO-A4.md`](AUDIO-A4.md) — file, rate and session adapters.
- [`UI.md`](UI.md) — the palette, type, widgets and accessibility rules.
- [`TESTS.md`](TESTS.md) — the categorized test inventory and improvement targets.
