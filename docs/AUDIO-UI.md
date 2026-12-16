# Audio page — two-tab design and implemented analysis

The Audio page has two tabs in 0.5.0: the existing
**Signal & mixer** page and a compact **Analysis** page with a live spectrum. The mockup remains
the design reference; this note records what is actually implemented and what is still open.

The mockup is [`mockups/audio-studio.html`](mockups/audio-studio.html) (interactive tabs, no
network requests). Values in the sheet are illustrative; no hardware row is claimed.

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
| Two-tab Audio page | `apps/vn-core-demo`: `AudioTab`, two `Role::Tab` buttons with the mockup's two-line kickers and raised active tab, the existing signal page as the first tab and the analysis view as the second | Implemented |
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

## Tests

- `vn-audio-analysis`: bin-centred sine frequency/amplitude, two-tone and DC calibration,
  silence floor, streamed-window parity, multiple windows, window sizes, power smoothing,
  reset, no-allocation `push` (including the smoothed path), malformed configurations and
  non-finite input.
- `vn-audio-io`: tap ring whole-frame drops, stereo frame order, sanitization, bad shapes,
  zero-frame refusal and a callback test that taps the rendered output under the allocation
  guard.
- `vn-ui`: spectrum chart axes/bins, peak marker and label, long-series cap, non-finite bins,
  empty/malformed no-data state.
- `vn-core-demo`: both tabs draw without a device, the analysis tab does not duplicate the
  signal controls, the L/R selector switches analyzers and the selected window/smoothing are
  shown. The header chips, the narrow-width fit of both tabs, and the current audio-page cards
  and controls are covered headlessly.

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

## Proposed Helm-shaped page

This document describes the implemented two-tab page. A Helm-shaped synth surface has been
studied and mocked up separately: the Synth tab would carry the oscillator/sub/mixer/filter/
envelope/LFO/voice controls and the Analysis tab would keep the existing spectrum. The
visualisation inventory and the pure-Rust custom widget plan are in
[`AUDIO-HELM.md`](AUDIO-HELM.md); the design reference is
[`mockups/audio-helm.html`](mockups/audio-helm.html). This is a proposal, not the current
page, and the engine gaps it exposes stay tracked in [`AUDIO-SYNTH.md`](AUDIO-SYNTH.md).

## Related

- [`AUDIO.md`](AUDIO.md) — the engine contract and the existing A2 Audio page.
- [`AUDIO-SYNTH.md`](AUDIO-SYNTH.md) — the Helm comparison and the synthesizer-core plan.
- [`AUDIO-HELM.md`](AUDIO-HELM.md) — the Helm front-end study, visualisations and widget plan.
- [`AUDIO-A3.md`](AUDIO-A3.md) — the device runbook and open hardware rows.
- [`AUDIO-A4.md`](AUDIO-A4.md) — file, rate and session adapters.
- [`UI.md`](UI.md) — the palette, type, widgets and accessibility rules.
- [`TESTS.md`](TESTS.md) — the categorized test inventory and improvement targets.
