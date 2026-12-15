# Audio page — two-tab design and implemented analysis

The Audio page now has two tabs on the development line after 0.4.9: the existing
**Sinal & mixer** page and a compact **Análise** page with a live spectrum. The mockup remains
the design reference; this note records what is actually implemented and what is still open.

The mockup is [`mockups/audio-studio.html`](mockups/audio-studio.html) (interactive tabs, no
network requests). Values in the sheet are illustrative; no hardware row is claimed.

![Audio page, Sinal tab, dark](mockups/audio-studio.png)

![Audio page, Análise tab](mockups/audio-studio-analysis.png)

Light render: [`mockups/audio-studio-light.png`](mockups/audio-studio-light.png).

## What is implemented

| Piece | Implementation | Status |
| --- | --- | --- |
| Two-tab Audio page | `apps/vn-core-demo`: `AudioTab`, two `Role::Tab` buttons, the existing signal page as the first tab and the analysis view as the second | Implemented |
| Bounded output tap | `vn-audio-io`: `Output::start_with_tap`, `Output::start` remains the no-tap form, `OutputTapHandle` drains planar frames; the callback copies sanitized engine output into an SPSC ring and never runs an FFT | Implemented |
| Spectrum calculation | `vn-audio-analysis`: `SpectrumAnalyzer`, fixed power-of-two window, periodic Hann window, preallocated `rustfft` plan and scratch, dBFS bins, peak, no allocation in `push` | Implemented |
| Spectrum graphic | `vn-ui::chart::SpectrumChart` (and the `spectrum` helper): log-frequency axis, dBFS grid, bucket-maximum sampling, optional peak marker, bounded points and a no-data state | Implemented |
| Live UI path | The worker opens the output with the tap; `AudioUi` drains at most `SPECTRUM_DRAIN_FRAMES` per UI frame, feeds the analyzer and exposes `spectrum_bins`, `spectrum_bin_hz`, `spectrum_peak`, `spectrum_windows` and `spectrum_dropped_frames` | Implemented |
| Spectrum in the second tab | The analysis tab draws the chart, the peak line and the dropped-frame count, then the existing device/rate/latency/graph strip and diagnostics | Implemented |

The renderer is deliberately outside the engine: `vn-audio` still has no FFT, no analysis
scratch and no tap logic. The device callback's extra work is a bounded copy into the ring;
the analysis adapter is on the control side.

## Limits and honest statements

- The displayed spectrum is **channel L** of the engine output, after the graph and before
  device sample conversion. Stereo selection is not implemented.
- The default analysis window is **1024 frames** with a periodic Hann window. At 48 kHz that
  is 46.9 Hz per bin. A different window is an API choice, not yet an Audio-page control.
- The chart's frequency axis defaults to **20 Hz–20 kHz** and dB range to **-120..0 dBFS**.
  It displays one completed window; it is not a calibrated laboratory measurement and makes no
  hardware claim.
- The tap ring is bounded and a full ring drops frames. The UI shows the dropped count; it
  does not hide a gap.
- The second tab shows the existing device strip and diagnostics, not the mockup's idealized
  session chain. The reference application has no file/rate/session playback surface yet, so
  no fabricated session is drawn. The session/rate/file adapters remain library and test
  surfaces.
- The spectrum is computed from the output tap, not from an offline copy of the source
  settings. It reflects what the running engine actually produced.

## Tests

- `vn-audio-analysis`: bin-centred sine frequency/amplitude, silence floor, streamed window
  parity, no-allocation `push`, malformed configurations and non-finite input.
- `vn-audio-io`: tap ring whole-frame drops, sanitization, bad shapes, zero-frame refusal and
  a callback test that taps the rendered output under the allocation guard.
- `vn-ui`: spectrum chart axes/bins, peak marker, empty/malformed no-data state.
- `vn-core-demo`: both tabs draw without a device, and the analysis tab does not duplicate the
  signal controls.

## Still open

1. **A3 hardware evidence:** real device rows, the real input callback guard and the 24-hour
   soak are still the honest gaps; this UI is not a hardware test.
2. **Stereo spectrum:** a channel selector or two spectrum series would be useful; the first
   implementation is channel L only.
3. **Window and resolution controls:** the 1024-frame Hann default is fixed; a user-selectable
   window or smoothing policy needs its own contract and tests.
4. **Session/codec surface:** the mockup's file → rate → engine → device chain and codec
   matrix are not in the page because the demo does not yet play files through a session.
5. **Real-window review:** the headless tests prove text and draw paths, not the final visual
   spacing on every platform.
6. **Sample corpus and more codecs:** still deferred; they are content work, not spectrum
   work.

## Related

- [`AUDIO.md`](AUDIO.md) — the engine contract and the existing A2 Audio page.
- [`AUDIO-A3.md`](AUDIO-A3.md) — the device runbook and open hardware rows.
- [`AUDIO-A4.md`](AUDIO-A4.md) — file, rate and session adapters.
- [`UI.md`](UI.md) — the palette, type, widgets and accessibility rules.
- [`TESTS.md`](TESTS.md) — the categorized test inventory and improvement targets.
