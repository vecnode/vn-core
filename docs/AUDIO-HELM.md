# Helm reference measurements

**Status: R4b complete and E1–E10 parity implemented (2026-12-17).** Helm is a behavioural
reference for the vn-audio synth engine, not a dependency. This record is the fixture set,
the measured deltas and the tolerances behind the “Helm-shaped” comparison. The E1–E10
engine/DSP gaps are now resolved and guarded by `crates/vn-audio/tests/helm.rs`; the 0.5.6
measurements below are the current values. No Helm source, patch, skin or other GPL asset is
committed, and no CI job requires Helm.

The pinned reference is `mtytel/helm` commit
`abdedd527e6e1cf86636f0f1e8a3e75b06ed166a`. It was compiled out-of-tree from `mopo/src/*.cpp`,
`src/synthesis/*.cpp` and `src/common/helm_common.cpp` without JUCE, with
`g++ -std=c++11 -O2 -DNDEBUG` (tested with MinGW GCC 9.2.0 on Windows 11). The small Helm and
vn-core fixture harnesses are out-of-tree as well; the fixture parameters and measurement
definitions are recorded below so the comparison can be repeated.

## 1. Fixture protocol

- **Rate and block:** 48 kHz, 64-frame blocks, one note at a time.
- **Note:** MIDI 69 (A4, 440 Hz), velocity 1.0. The first 1.5 s after parameter setup is silent
  pre-roll so Helm's smoothed controls (notably delay time, filter cutoff and the sub
  oscillator volume) settle before the note starts.
- **Measurement window:** the 2.0 s after note-on. Analysis uses the left channel only.
- **Helm controls:** Helm's quadratic-skew controls store the square of the physical value for
  some parameters. The fixture table gives the physical target; the harness set
  `amp_attack = sqrt(0.05)`, `amp_decay = sqrt(0.2)`, `amp_release = sqrt(0.15)`,
  `osc_1_volume = 1.0`, `volume = 1.0` and `sub_volume = sqrt(0.5)` where those values are
  used. Helm's `resonance` magnitude `0.1011782` maps to Q `0.71`; vn-core's Q was set to
  `0.71`.
- **vn-core controls:** the routed template is used with master gain 0 dB and channel-strip
  gain 0 dB; the oscillator level is 100% unless stated, and the filter is bypassed for
  oscillator-only fixtures. Scheduled parameter events are applied at frame 0; the note-on
  event is at the end of the pre-roll. The fixed `Envelope` defaults and the R4a split amplitude
  envelope are the production paths.
- **Raw data:** both harnesses wrote one 32-bit little-endian float per frame. The measurement
  script applied the same estimator to both files.

The measurement window starts after the pre-roll, so all times below are relative to note-on.

### Fixture definitions

Common settings not listed below: oscillator A level 100% (Helm physical value 1.0, vn-core
100%), oscillator B off, sub and noise off, amp envelope attack 0 / decay 0 / sustain 100% /
release 0, filter off, all five effects off, arpeggio off, one voice.

| Fixture | Oscillator | Filter | Envelope / routing / effect |
| --- | --- | --- | --- |
| `osc_sine` | sine | off | steady |
| `osc_triangle` | triangle | off | steady |
| `osc_square` | square | off | steady |
| `osc_saw` | saw up | off | steady |
| `osc_unison` | saw up, 5 voices, 10 cents detune | off | steady |
| `osc_sub` | sine 50% + sine sub one octave down 50% | off | steady |
| `osc_noise` | oscillator A off, noise 100% | off | steady |
| `filter_lp24_saw` | saw up | 24 dB low-pass, 880 Hz, Q 0.71, blend 0 | steady |
| `filter_hp24_saw` | saw up | 24 dB high-pass, 880 Hz, Q 0.71, blend 2 | steady |
| `envelope_adsr` | sine | off | attack 50 ms, decay 200 ms, sustain 50%, release 150 ms; note off 0.6 s |
| `lfo_cutoff_2hz` | saw up | 24 dB low-pass, 880 Hz, Q 0.71 | sine LFO at 2 Hz, ±12 semitones on cutoff |
| `step_cutoff_8sps` | saw up | 24 dB low-pass, 880 Hz, Q 0.71 | 4 steps `[-1,+1,-1,+1]` at 8 steps/s, ±12 semitones on cutoff |
| `amp_envelope_cutoff` | saw up | 24 dB low-pass, 880 Hz, Q 0.71 | ADSR as `envelope_adsr`; amplitude envelope ±12 semitones on cutoff; note off 0.6 s |
| `effect_distortion` | sine | off | soft clip, 12 dB drive, mix 100% |
| `effect_delay` | sine | off | 250 ms delay, 0 feedback, wet mix 100%; note off 64 ms; 5 ms amp release |
| `effect_reverb` | sine | off | feedback 0.9, damping 0.5, wet mix 100%; note off 64 ms; 5 ms amp release |
| `effect_formant` | saw up | off | formant X 0.5, Y 0.5 |
| `effect_stutter` | sine | off | repeat 8 Hz, resample 2 Hz, softness 20% |

The routing is the same on both engines: `mono_lfo_1 → cutoff` is vn-core depth `0.2` of
the five-octave cutoff range, matching Helm's ±12 semitones. `step_sequencer → cutoff` uses
the same depth. The R4a fixture routes `amp_envelope → cutoff` through the routed voice
matrix, where `amp_envelope` is the amplitude envelope's control level (`0..=1`). Helm's
`amp_envelope` source and vn-core's `ModulationSource::AmplitudeEnvelope` were both connected
to the cutoff destination.

## 2. Measurement definitions

- **Peak and RMS** are over the steady measurement window (0.5–1.5 s) for steady fixtures, or
  over the whole 2.0 s render for the envelope/modulation/effect fixtures as noted.
- **Fundamental and harmonics** use a 1.0 s rectangular DFT at `440 × n` Hz starting at 0.5 s.
  A harmonic's level is the peak amplitude recovered from that bin (2 × |DFT| / N). Values
  below about `1e-5` are noise-floor spurs and are not interpreted as audible harmonics.
- **Filter curves** are `20 log10(filtered harmonic / the same harmonic of the unfiltered
  osc_saw fixture)` for the same engine. This separates the filter response from the
  oscillator's own harmonic level.
- **Envelope timing** uses a 10 ms moving RMS. Onset is the time to the envelope maximum;
  sustain is the mean RMS over 0.55–0.59 s; decay is the time from the peak until the RMS is
  within +1 dB of sustain; release is the time after note-off until the RMS reaches −40 dB of
  sustain.
- **Modulation frequency** comes from the spectral centroid of 2048-frame Hann windows with a
  512-frame hop, then the peak of a zero-padded FFT of the centroid series. The latency of
  the analysis window is not corrected, so the reported frequency is the modulation rate.
- **Centroid windows** for `amp_envelope_cutoff` are the mean spectral centroid over 50–150 ms,
  450–550 ms and 650–750 ms after note-on.

## 3. Results

### 3.1 Oscillators

| Fixture | Helm peak | vn-core peak | Helm RMS | vn-core RMS | Helm fundamental | vn-core fundamental |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `osc_sine` | 1.0002 | 1.0004 | 0.7073 | 0.7074 | 1.0002 | 1.0004 |
| `osc_triangle` | 0.9927 | 0.9880 | 0.5775 | 0.5774 | 0.8107 | 0.8107 |
| `osc_square` | 1.1904 | 1.0350 | 0.9964 | 0.9918 | 1.2735 | 1.2734 |
| `osc_saw` | 1.1673 | 1.0048 | 0.5742 | 0.5702 | 0.6368 | 0.6367 |
| `osc_unison` | 2.1000 (clipped) | 2.1000 (clipped) | 0.7578 | 0.7596 | 0.4891 | 0.4435 |
| `osc_sub` | 0.8842 | 0.8900 | 0.5001 | 0.5000 | 0.5001 | 0.5002 |
| `osc_noise` | 1.0238 | 1.0359 | 0.5782 | 0.5765 | — | — |

- The four single-voice waveforms agree closely on RMS and on the first five harmonics.
  For triangle, square and saw the harmonic levels (H2–H5) are within 0.1 dB of each other.
  Helm's fixed-point square and saw peak at 1.19 and 1.17 while vn-core's band-limited waves
  peak near 1.0; the RMS values still agree within 0.04 dB (square) and 0.06 dB (saw).
- The sine fixtures have no interpreted harmonics; residual spurs are below −140 dB in both
  engines (the apparent H3/H5 “dB” values in the raw report are spurs).
- `osc_sub` matches closely: a 50%/50% sine plus one-octave-down sub gives RMS 0.5001/0.5000,
  primary 0.5001/0.5002 and sub 0.5000/0.4998.
- `osc_noise` has the expected uniform-noise RMS of about 0.577 in both engines.
- **Unison now follows Helm (E5).** The five-voice saw with 10 cents detune uses Helm's
  `1 / sqrt(floor(voices / 2) + 1)` gain table and the voice graph ends in Helm's ±2.1 master
  hard clip. It measures 0.7596 RMS and 2.1000 peak against Helm's 0.7578 and 2.1.
- **Oscillator peak shape is a recorded decision (E6).** The band-limited single voices keep
  their own normalisation: saw peaks at 1.0048 and square at 1.0350, while Helm's fixed-point
  tables ring to 1.17/1.19. RMS and H2–H5 agree within 0.1 dB, so the peak shape is not copied.

### 3.2 Filter curves

Values are dB relative to the engine's own unfiltered saw, at harmonics 1–10 (440–4400 Hz).

| Harmonic | LP24 Helm | LP24 vn-core | HP24 Helm | HP24 vn-core |
| ---: | ---: | ---: | ---: | ---: |
| 1 | −0.26 | −0.26 | −24.77 | −24.71 |
| 2 | −5.07 | −5.06 | −4.82 | −4.74 |
| 3 | −14.66 | −14.67 | −1.68 | −1.58 |
| 4 | −22.55 | −22.51 | −1.83 | −1.74 |
| 5 | −30.30 | −30.28 | −2.19 | −2.11 |
| 6 | −38.23 | −38.20 | −2.68 | −2.61 |
| 7 | −46.46 | −46.43 | −3.38 | −3.33 |
| 8 | −55.90 | −55.83 | −4.18 | −4.15 |
| 9 | −68.39 | −67.87 | −4.92 | −4.90 |
| 10 | −71.65 | −71.80 | −5.52 | −5.50 |

The 24 dB low-pass and high-pass responses now follow Helm's two-stage state-variable chain
(square-rooted resonance and the inter-stage soft clip, E2). They match Helm within 0.1 dB
at every measured harmonic; previously the low-pass retained up to about 15 dB more energy
at H9–H10.

### 3.3 Envelope

| Metric | Helm | vn-core |
| --- | ---: | ---: |
| peak | 0.9878 | 0.9930 |
| RMS over the whole render | 0.2114 | 0.2123 |
| sustain RMS (0.55–0.59 s) | 0.3536 | 0.3538 |
| time to peak (onset) | 51.7 ms | 53.0 ms |
| decay to +1 dB of sustain | 71.0 ms | 71.0 ms |
| release to −40 dB of sustain | 124.9 ms | 125.0 ms |

The vn-core envelope now uses Helm's exponential law for decay and release (E1): over the
stated time the distance to sustain, or to zero for release, shrinks to 1/256. Attack remains
linear. The fixture agrees on onset within 1.3 ms, sustain within 0.01 dB, and both decay and
release within 0.1 ms.

### 3.4 Modulation

| Fixture | Helm modulation | vn-core modulation | Helm centroid range (mean) | vn-core centroid range (mean) |
| --- | ---: | ---: | ---: | ---: |
| `lfo_cutoff_2hz` | 1.983 Hz | 1.984 Hz | 439–595 Hz (500) | 439–595 Hz (500) |
| `step_cutoff_8sps` | 3.994 Hz | 3.994 Hz | 434–596 Hz (520) | 433–595 Hz (519) |

The step fixture alternates −1 and +1 on consecutive steps at 8 steps/s, so the audible
modulation is 4 cycles/s; both engines measure the same 4 Hz. The LFO and step modulation
rates agree to better than 0.002 Hz and the centroid means agree within 0.4%. These values
were re-measured with the 2,048-frame Hann / 512-frame hop centroid analysis used by
`crates/vn-audio/tests/helm.rs`.

`amp_envelope_cutoff` is the R4a source fixture (ADSR as above; note off at 0.6 s;
amplitude envelope drives the cutoff by one octave at full level).

| Metric | Helm | vn-core |
| --- | ---: | ---: |
| peak | 0.8421 | 0.8596 |
| RMS over the render | 0.1395 | 0.1539 |
| centroid, 50–150 ms | 545 Hz | 558 Hz |
| centroid, 450–550 ms | 534 Hz | 548 Hz |
| centroid, 650–750 ms | 469 Hz | 487 Hz |

Both engines open the filter during the attack and hold the sustain modulation near the same
centroid. The vn-core level is +0.85 dB above Helm, and the three centroid windows are 2.4%,
2.6% and 3.7% higher. The E1 fixture in `crates/vn-audio/tests/helm.rs` guards the release law;
the centroid windows are now guarded by the routed amp-envelope fixture in that file.

### 3.5 Effects

**Distortion (soft clip, 12 dB drive, 100% mix; sine input):**

| Metric | Helm | vn-core |
| --- | ---: | ---: |
| peak | 1.0031 | 0.9993 |
| RMS | 0.9140 | 0.9138 |
| fundamental | 1.2382 | 1.2378 |
| H3 | 0.3357 | 0.3359 |
| H5 | 0.1411 | 0.1411 |

The distortion shape matches to the reported precision; this is the closest fixture in the
set.

**Delay (250 ms, no feedback, wet-only):**

| Metric | Helm | vn-core |
| --- | ---: | ---: |
| peak | 1.0083 | 1.0205 |
| RMS, 250–290 ms echo | 0.7044 | 0.7058 |
| RMS, 500–540 ms | 0.000030 | 0.0000000006 |
| RMS, 1000–1100 ms | ≈0 | ≈0 |

The dry window is zero in both because the fixture is wet-only. The echo is in the same window
and its RMS agrees within 0.02 dB.

**Reverb (feedback 0.9, damping 0.5, wet-only):**

| Metric | Helm | vn-core |
| --- | ---: | ---: |
| peak | 0.6281 | 0.6409 |
| RMS over the render | 0.0874 | 0.0853 |
| RMS, 100–200 ms | 0.3166 | 0.3103 |
| RMS, 300–400 ms | 0.0880 | 0.0948 |
| RMS, 600–700 ms | 0.0491 | 0.0503 |
| RMS, 1000–1100 ms | 0.0109 | 0.0126 |

The vn-core reverb now uses Helm's `REVERB_INPUT_GAIN = 0.015` and an equal-power dry/wet
crossfade (E3). The 24.4 dB level discrepancy recorded in R4b is gone; the decay shape remains
close (the 300–400 ms window is −10.9 dB relative to 100–200 ms in vn-core against −11.1 dB in
Helm).

**Formant (X 0.5, Y 0.5, saw input):**

| Metric | Helm | vn-core |
| --- | ---: | ---: |
| peak | 2.1000 (hard clip) | 2.1000 (hard clip) |
| RMS | 1.8551 | 1.8559 |
| H2/H1 | −40.1 dB | −42.2 dB |
| H3/H1 | −13.1 dB | −13.0 dB |
| H5/H1 | −26.7 dB | −26.8 dB |
| H6/H1 | −27.3 dB | −27.6 dB |
| H8/H1 | −27.5 dB | −27.7 dB |

The formant has the same vowel family in its low partials (H2/H1 within about 2.1 dB, H3/H1
within 0.1 dB, H5/H1 within 0.05 dB) and both voices reach the 2.1 hard clamp. The recorded
quality difference is the formant's DC offset, which has the opposite sign in the two engines
(Helm about +0.017, vn-core about −0.016).

**Stutter (8 Hz repeat, 2 Hz resample, 20% softness; sine input):**

| Metric | Helm | vn-core |
| --- | ---: | ---: |
| peak | 1.0002 | 1.0004 |
| RMS | 0.6614 | 0.6617 |
| mean 10 ms RMS envelope | 0.6449 | 0.6456 |
| std of 10 ms RMS envelope | 0.1467 | 0.1449 |

The stutter now follows Helm's capture/loop clock and cosine window, including the capture
pass (E7), so its level and roughness agree within the fixture tolerance.

### 3.6 Signal quality

The non-harmonic floor is the RMS power outside the 440 Hz harmonic bins over the same 1 s
window (0.5–1.5 s after note-on). It measures aliasing plus numerical noise, not the intentional
harmonic signal. Both engine outputs were written as 32-bit float for the external run, so the
vn-core sine residual is at the file floor rather than the engine's true floor.

| Metric | Helm | vn-core |
| --- | ---: | ---: |
| Sine residual | −102.1 dBFS | −156.3 dBFS (f32 floor) |
| Sine SINAD | 99.0 dB | ≥153 dB (f32 floor) |
| Triangle non-harmonic floor | −105.6 dBFS | −76.7 dBFS |
| Square non-harmonic floor | −73.7 dBFS | −37.1 dBFS |
| Saw non-harmonic floor | −76.6 dBFS | −40.4 dBFS |
| Unison peak | 2.1 | 2.1 |
| Formant DC | +0.0165 | −0.0151 |

The vn-core sine is much cleaner than Helm's fixed-point lookup, while Helm's band-limited
triangle, square and saw are markedly cleaner than vn-core's current anti-aliasing at A4. The
in-repo guards are in `crates/vn-audio/tests/quality.rs`: sine SINAD above 120 dB, saw/square/
triangle non-harmonic floors at −39/−36/−75 dBFS, and steady oscillator DC below 0.001. The
Helm values are recorded from the out-of-tree reference run; the saw/square thresholds are a
regression baseline, not a claim of Helm-level quality. Closing that 29–36 dB gap remains a
separate DSP task.

## 4. Tolerances used for future changes

These are reference guards; the rows covered by the hermetic tests in
`crates/vn-audio/tests/helm.rs` and `crates/vn-audio/tests/quality.rs` are enforced there. A
change that moves a value past a guard should update this document and explain the change.

| Family | Guard | Observed in this run |
| --- | --- | --- |
| Oscillator single-voice RMS and fundamental | ±0.5 dB | ≤0.12 dB |
| Oscillator single-voice harmonics H2–H5 | ±0.5 dB | ≤0.08 dB |
| Unison RMS | ±1.5 dB | 0.02 dB |
| Unison peak | ±0.05 | 0.00 |
| Filter curve through H3 | ±1.5 dB | ≤0.13 dB |
| Filter curve above H3 | ±1.5 dB | ≤0.15 dB |
| Envelope onset | ±5 ms | 1.3 ms |
| Envelope sustain level | ±0.1 dB | 0.01 dB |
| Envelope decay/release | ±15 ms | 0.0 / 0.1 ms |
| LFO and step modulation rate | ±0.05 Hz | ≤0.0016 Hz |
| Modulation centroid mean | ±5% | ≤3.8% |
| Amplitude-envelope-source peak | ±0.5 dB | 0.44 dB |
| Amplitude-envelope-source RMS | ±2 dB | 1.56 dB |
| Distortion peak/RMS/fundamental/H3 | ±0.1 dB | ≤0.01 dB |
| Delay echo RMS | ±0.5 dB | 0.02 dB |
| Reverb peak / RMS | ±0.15 / ±0.02 | 0.013 / 0.0021 |
| Formant RMS | ±0.35 | 0.0008 |
| Formant H5/H1 | ±8 dB | 0.05 dB |
| Stutter RMS | ±0.06 | 0.0003 |
| Stutter envelope mean / deviation | ±0.08 / ±0.05 | 0.0007 / 0.0018 |
| Reverb absolute gain | not compared (24.4 dB input-gain divergence) | 24.5 dB |
| Reverb relative decay (300–400 vs 100–200 ms) | ±2 dB | 0.6 dB |
| Formant normalised H2/H1 and H3/H1 | ±3 dB | ≤2.6 dB |
| Stutter RMS | ±0.5 dB | 0.16 dB |

## 5. What is still outside this fixture pass

- The Helm **arpeggiator** is not part of this engine-level set because vn-core clocks its
  arpeggiator on the control side; step-sequencer timing is covered above and the arpeggiator
  has its own ordering and octave tests.
- Helm's **formant per-band tuning**, **per-voice waveform/LFO traces** and the later
  **mockup-parity UI pass** were outside the routing slice. F1 and M1 added the first two and
  the Synth page's formant tuner/XY pad, waveform/LFO traces, destination overlay and MIDI
  zone/RPN rows; this fixture document remains the measured reference and does not claim new
  Helm parity numbers for those additions.
- No Helm patch import is implied. The factory bank remains vn-core's original 24 patches.

The UI-side Helm differences (H1–H14 and U1–U5) are all delivered; the closed difference list is
[`AUDIO-HELM-PARITY.md`](AUDIO-HELM-PARITY.md) and the delivered plan record is
[`AUDIO-UI-PLAN.md`](AUDIO-UI-PLAN.md). The full port gap register for next versions (the
measured DSP deltas in this file plus MIDI, patch/bank, host and verification gaps) is
[`AUDIO-HELM-GAPS.md`](AUDIO-HELM-GAPS.md). The delivered board and control polish are recorded
in [`AUDIO-UI.md`](AUDIO-UI.md); this document remains the separate measured-engine record.
