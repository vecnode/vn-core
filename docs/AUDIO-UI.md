# Audio page — tabbed studio proposal

This is a design proposal for the reference application's Audio page, not an implementation.
The A2 page is one scroll; this proposal gives the same engine, device and adapter facts an
information architecture that separates creation, engineering, graph state, content and
evidence. The mockup is in
[`mockups/audio-studio.html`](mockups/audio-studio.html) (interactive tabs; no network
requests) with dark/light renders below. Every number in the mockup is illustrative; no
hardware row is claimed.

![Audio page with tabs, dark](mockups/audio-studio.png)

![Audio page with tabs, light](mockups/audio-studio-light.png)

The other tabs are shown by the same HTML. Static renders:

| Tab | Render |
| --- | --- |
| Dispositivo | [`mockups/audio-studio-device.png`](mockups/audio-studio-device.png) |
| Arquivos | [`mockups/audio-studio-files.png`](mockups/audio-studio-files.png) |

## Why tabs

The Audio page now carries three different jobs:

- a **sound designer** choosing a source, envelope, filter, gain and pan, and reading analysis;
- a **sound engineer** checking the device, callback, clocks, latency and recovery;
- a **library user** seeing what the engine, file, rate and session layers actually delivered.

One scroll makes all three compete for the first screen. The tabs keep the creation controls
where they are and make the engineering and evidence facts deliberate. They also give the
library surfaces a place to become visible without turning the page into a diagnostic dump.

## Tab map

| Tab | For | Content in the mockup | Library surface |
| --- | --- | --- | --- |
| **Sinal & análise** | Sound design | Two voices, ADSR, source, gain, pan, filter, DC blocker, stereo meter, spectrum, parameter/readback chips | `Signal`, `Envelope`, `ChannelStrip`, `Mixer`, `DcBlocker`, `Filter`, parameter metadata, `Engine` and target readback |
| **Dispositivo** | Sound engineering | Stream state, rate/format/buffer, callback counters, underruns/overruns, declared vs measured latency, clock relation, session chain, rings, device identity and recovery | `Output`, `OutputStatus`, `InputTiming`, `OutputTiming`, `ClockRelation`, `LatencyReport`, `PlaybackSession`, `SessionLatency` |
| **Grafo** | Engine inspection | Current/prepared plans, node keys with latency/tail, event queue, retired plans, allocation guard | `GraphPlan`, `NodeKey`, plan latency/tail, scheduled-event capacity, engine/fade state |
| **Arquivos** | Content | WAV/FLAC matrix, rate profiles, 1:1 bypass, limits, feature flags, ring behaviour | `WavDecoder`, `WavEncoder`, `FlacDecoder`, `FlacEncoder`, `Limits`, `RateProfile`, `RateReport`, `FileSource`, `RateAdapter` |
| **Medição** | Evidence | Loopback report, external path, spread, captures, device path, soak/evidence counters, what may be claimed | `measure_round_trip`, `LatencyReport`, `ClockRelation`, A3 device protocol |

## Widgets worth keeping

- **A status pill with a verb, not a colour alone.** `aberto`, `limpo`, `não medido` and
  `feature flac` say what the state means; the tone is secondary.
- **The latency ladder.** Declared engine latency, declared adapter latency, declared total and
  measured device path are separate rows. A measured value is never folded into a declared one.
- **A bounded table.** Node keys, event queues and codec matrices are tables with a fixed row
  budget; they do not grow with the session.
- **A ring occupancy bar.** One bar per producer/consumer ring, with the bound named. It makes
  the control-side/audio-side split concrete.
- **A session chain.** File → rate → engine → device is drawn as four stages with the
  selected rate profile and declared latency; the audio callback is visibly not a codec or
  resampling site.
- **A spectrum and envelope panel.** Useful for sound design, but the spectrum needs an
  analysis source that does not exist in `vn-audio` today. See the next section.

## What is implemented and what is only proposed

| Piece | Status |
| --- | --- |
| Two-voice signal chain, ADSR, filter, mixer, meter and graph cards | **Implemented** in the A2 Audio page |
| Device selection, stream status, timing and counters | **Implemented** in the device layer; the A2 page exposes part of it |
| File WAV, optional FLAC, live rings, rate adapter and session composition | **Implemented** as libraries; not surfaced in the Audio page |
| Loopback measurement and latency report | **Library core implemented**; no Audio-page surface yet |
| Tabbed page and tab-strip state | **Proposed only** |
| Spectrum/analysis plot | **Proposed only**; no FFT/spectrum API is in the engine today |
| Rate/codec cards | **Proposed only**; data already exists in descriptors/reports |
| Soak counters and hardware evidence | **Not a UI feature by itself**; they come from recorded runs with a named machine, backend, device and duration |

The proposed spectrum is deliberately marked as a design element, not a promise that the
engine exposes an FFT. If a spectrum is built, it should be an off-callback analysis adapter with
bounded work and an explicit window/overlap contract; it should not put FFT scratch into
`Engine::process`.

## What the mockup deliberately does not claim

- No measured device latency, bit-perfect path or clock relation. Those rows show `—` or
  `Unmeasured` until a real loopback row exists.
- No other compressed codec. MP3/AAC/Ogg are labelled `futuro`.
- No hardware soak. The soak card is an evidence slot with zero rows.
- No implementation of tabs. The current page is still the A2 layout.

## Implementation slices

1. **Extract a real tab strip.** The Ollama dock already has a `Role::Tab` button pattern;
   promote the reusable part to the UI kit if a second page needs it. The Audio page owns only
   the selected tab.
2. **Move status, not the controls, into tabs.** Keep the signal chain in `Sinal`; move the
   stream/device facts to `Dispositivo`; keep the graph card in `Grafo`.
3. **Add the adapter tabs from existing metadata.** `Arquivos` needs no device: it reads
   codec support, limits, rate profiles and feature availability. `Medição` shows a report only
   when one exists.
4. **Surface session state honestly.** Show the file → rate → engine → device chain only when a
   `PlaybackSession` is active; otherwise show the empty state rather than fake stages.
5. **Headless tests for every tab.** Assert that every tab draws with no device, that `Role::Tab`
   and the selected state are in the accessibility tree, that an absent measurement is not
   rendered as zero, and that a narrow window still reaches every tab.

## Open questions

- Five tabs may be one too many. `Dispositivo` and `Medição` could merge for a first version if
  the session and hardware evidence live in the same place.
- Should the Audio page remember the last selected tab per profile, or always open `Sinal`?
- Should the spectrum ship as an analysis adapter, or stay out of the Audio page until a real
  second consumer needs it?
- The tab labels are Portuguese in the mockup to match the current screen; the final labels
  follow the application's copy decision.
- The mockup is a design sheet, not a pixel contract. The first implementation should be judged
  by the headless behavior tests and a review of the real window, not by matching this image.

## Related

- [`AUDIO.md`](AUDIO.md) — the engine contract and the existing A2 Audio page.
- [`AUDIO-A3.md`](AUDIO-A3.md) — the device runbook and the open hardware rows.
- [`AUDIO-A4.md`](AUDIO-A4.md) — file, rate and session adapters.
- [`UI.md`](UI.md) — the palette, type, widgets and accessibility rules.
- [`TESTS.md`](TESTS.md) — the categorized test inventory and improvement targets.
