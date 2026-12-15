# Audio A4 — file and rate adapters

**Status (2026-12-15).** A4.0 decisions are confirmed and A4.1–A4.4 are delivered on the
development line after the 0.4.8 release. `vn-audio-file` carries the bounded WAV codec and
the playback/recording adapters; `vn-audio-rate` carries the explicit `rubato` sample-rate
adapter. The pure engine and device crates gain no codec, file or resampler dependency.

The first codec set is WAV PCM 8/16/24/32-bit and IEEE float 32/64-bit. The container and the
sample conversion are implemented in-crate in safe Rust; `hound` was evaluated for the initial
PCM/float-32 path, but it does not expose 64-bit float, so the codec was replaced with our own
bounded RIFF/WAVE implementation rather than leaving a format hole. Compressed formats, a
sample corpus and a device-level file+rate+device session remain later work; no hardware,
bit-perfect or measured-latency claim is made here.

The engine contract is in [`AUDIO.md`](AUDIO.md); the device layer and open hardware evidence
are in [`AUDIO-A3.md`](AUDIO-A3.md); the platform order is in
[`AUDIO-PLATFORM.md`](AUDIO-PLATFORM.md).

## 1. A4.0 decisions (confirmed)

| Decision | Result |
| --- | --- |
| Crate layout | Two new MIT crates: `vn-audio-file` for bounded codecs and playback/recording adapters, `vn-audio-rate` for the explicit resampler. `vn-audio` is unchanged and `vn-audio-io` stays the device crate. |
| First codec scope | WAV PCM 8/16/24/32-bit and IEEE float 32/64-bit, mono/multi-channel, standard and WAVE_FORMAT_EXTENSIBLE headers. Unsupported and compressed tags are refused. |
| File-I/O boundary | The byte-slice codec core is always present. Filesystem access is an explicit `file` feature default; `--no-default-features` is the pure codec build. Live ring adapters are the `live` feature, also default. |
| WAV implementation | An in-crate safe-Rust RIFF/WAVE codec, with a bounded header scan, streaming blocks, typed errors, limits and clamp/non-finite rules. No external WAV codec dependency remains. The engine stays codec-free. |
| Resampler candidate | `rubato` 5.1.1 (MIT OR Apache-2.0) with `default-features = false`: the async sinc/poly profiles are used; the FFT feature is not pulled in. A future extension can replace the adapter behind the same report. |
| Adapter-latency contract | A separate typed [`RateReport`](../crates/vn-audio-rate/src/lib.rs) carries latency at the output rate, tail input frames, flush chunks, flush output max and quality profile. It is not engine node latency and not a device measurement. |
| Composition boundary | The application or session owner composes file → engine → rate adapter → device. The file and rate crates do not depend on cpal; the device crate does not pull in codecs, files or a resampler. |
| Fixtures and corpus | Deterministic synthetic PCM fixtures in tests. No sample corpus is committed in this slice. |
| Safety policy | Caller-overridable `Limits`; checked arithmetic; typed errors with offsets/fields; no allocation from untrusted header sizes; non-finite samples refused; integer encoding clamps to full scale. |
| Licence decision | New audio crates are MIT; `rubato` is MIT OR Apache-2.0. `symphonia` (MPL-2.0) stays deferred and is not a dependency. The WAV codec adds no third-party licence. |

The licence facts were reviewed against the crates: `rubato` is MIT OR Apache-2.0 and
`symphonia` is MPL-2.0. `symphonia` was not adopted for the lossless WAV slice.

## 2. Delivered slices

### A4.1 — bounded WAV codec core

`vn-audio-file` exposes the streaming `WavDecoder<R: Read>` and `WavEncoder<W: Write + Seek>`
along with:

- `AudioSpec { sample_rate, channels, format }` and `SampleFormat::{Pcm8, Pcm16, Pcm24,
  Pcm32, Float32, Float64}`;
- `Limits` with conservative defaults: 64 channels, 65,536 frames per call, 1,000,000,000
  declared total frames and a 4 GiB file byte limit; every field is caller-overridable;
- `Error` variants for I/O, malformed WAV, unsupported format, invalid spec, channel/frame/
  byte limits, short buffers, non-finite samples, unfinished frames, engine rate/channel
  mismatches, engine refusals and live-ring construction;
- streaming `read_into` and `write_planar` methods that take caller-owned planar `f64`
  blocks, never allocate from a header's declared duration and never require the whole file
  in memory;
- `FileDecoder`/`FileEncoder` behind the `file` feature. `FileDecoder::open` checks the file's
  byte length before decode.

The container implementation scans RIFF chunks with a fixed-size skip buffer, validates the
`fmt ` payload (including the WAVE_FORMAT_EXTENSIBLE subformat GUID), checks block alignment
and the data chunk's frame arithmetic, and reads or writes one interleaved frame at a time
through a preallocated frame buffer. The encoder writes standard PCM/IEEE-float headers for
the small layouts and WAVE_FORMAT_EXTENSIBLE for wider layouts, pads an odd data chunk on
finalize and updates both RIFF and data sizes. All arithmetic is checked and malformed input
becomes a typed error.

Tests in `crates/vn-audio-file/src/wav.rs` cover:

- encode → decode bit-exact at the same rate for all six supported formats and channel
  counts 1, 2 and 3 (integer fixtures use their exact normalized values);
- float bit preservation for negative zero and subnormals in both float widths;
- standard and WAVE_FORMAT_EXTENSIBLE header layout for PCM and float-64;
- decode partition invariance with block sizes 1, 2, 5, 16, the whole file and one past the
  end;
- malformed header, truncated data and an error on a partial frame;
- unsupported format tags, per-call, channel and buffer limits;
- non-finite samples refused on encode and integer clamping at full scale.

### A4.2 — playback and recording through the engine

`render_wav_through_engine` decodes a WAV block, feeds the engine's external inputs through
`Engine::render_offline` and encodes the engine output. `record_engine` drives the same
offline path for an engine with no external inputs and encodes its output. Both validate the
rate, channel counts, block size and encoder spec before rendering.

The live path is a pair of bounded `vn_audio::Processor`s:

- `FileSource` is a generator whose control-side `FileSourceHandle` pushes whole planar frames
  into an SPSC ring. Its callback pops samples, zero-fills a missing frame and counts the
  underrun; it never allocates, locks or reads a file.
- `FileSink` is a sink that pushes whole engine frames into an SPSC ring. A full ring drops
  whole frames and counts them. Its control-side `FileSinkHandle` drains planar blocks and
  exposes the drop count.

The `live` feature adds `rtrb` and is default; `--no-default-features` is the pure codec build.
Tests cover playback through an engine, a source underrun, a sink recording the engine output
byte for byte, full-ring whole-frame drops and construction refusals. The integration test
`crates/vn-audio-file/tests/no_alloc_live.rs` installs `assert_no_alloc` and proves the
source/sink render path allocates nothing.

**Remaining composition.** This slice provides the adapters; it does not add a
file+rate+device session type to `vn-audio-io`. The application/session owner composes the
three by supplying the source/sink handles to the engine and the device layer. The advertised
adapter latency is available from `RateReport` for that owner to aggregate separately from
engine node latency and measured device latency.

### A4.3 — explicit sample-rate adapter

`vn-audio-rate` exposes `RateAdapter`, `RateProfile::{Fast, Balanced, High}`, `RateReport`,
`RateBlock` and `RateError`. Significant details:

- `RateAdapter::new(input_rate, output_rate, channels, profile, chunk_frames)` builds a fixed
  input-block streaming `rubato::Async` resampler. `Fast` is cubic polynomial interpolation;
  `Balanced` is a 64-tap Blackman sinc; `High` is a 128-tap Blackman-Harris sinc.
- `process_block` consumes the next fixed input block and writes a variable output block in
  caller-owned buffers. Buffers may be longer than required; the returned `RateBlock` names
  the consumed/produced frames.
- `flush_into` feeds the declared zero-input tail and returns output frames; `flush_chunks_left`
  reports what remains. The report declares input chunk size, output max, latency at the output
  rate, tail input frames, flush chunks and flush output max.
- `RateAdapter::bypass` is the explicit 1:1 path: it copies blocks bit for bit, reports zero
  latency and zero tail, and is tested for equality.
- `RateAdapter::new` at equal rates still runs the explicitly selected profile; bypass is a
  separate explicit choice, never hidden.

Tests measure fitted-sine residual (SINAD-style error in dB) at 48 → 96 kHz for the profiles
and at 44.1 ↔ 48, 48 ↔ 96 and 44.1 ↔ 96 kHz for the high profile. They require high-quality
error below −90 dB, balanced below −80 dB and fast below −25 dB in the tested setting, and
assert that high is no worse than balanced. They also cover the report fields, the 1:1 bypass
and typed invalid-rate/channel/buffer errors. The report is independent of a device
measurement; no measured hardware latency is claimed.

### A4.4 — integration and evidence

- `Cargo.lock` records `rubato` and its resolved dependencies; the new crates are workspace
  members and MIT.
- `NOTICE`, `docs/THIRD-PARTY-NOTICES.md`, `README.md`, `AGENTS.md`, `docs/AUDIO.md`,
  `docs/AUDIO-CONFORMANCE.md`, `docs/AUDIO-PLATFORM.md`, `docs/PLAN.md` and the changelog
  record the new crates, dependencies and adapter contract.
- `xtask audit` treats `vn-audio-rate` as pure; `vn-audio-file` is the explicit file/live
  adapter and is not claimed pure because the `file` and `live` features are its purpose.
- The engine (`vn-audio`) still has no codec, file or resampler dependency; the device crate
  (`vn-audio-io`) gains no such dependency either.

## 3. Test matrix and evidence

| Check | Where | Result |
| --- | --- | --- |
| Same-rate lossless round trip, all supported formats/channels | `vn-audio-file` unit tests | Pass, including float 64 |
| Float bit preservation, negative zero and subnormals | `vn-audio-file` unit tests | Pass |
| Standard and WAVE_FORMAT_EXTENSIBLE header layout | `vn-audio-file` unit tests | Pass |
| External container read of float-64 output | `cargo run -p vn-audio-file --example roundtrip -- target/float64.wav`, then `ffprobe` | `pcm_f64le`, 48 kHz, 1 ch, 3.1 Mb/s; exact in-adapter readback |
| Partition-invariant streaming decode | `vn-audio-file` unit tests | Pass |
| Malformed/truncated/oversized/unsupported refusals | `vn-audio-file` unit tests | Pass |
| Playback through the engine, recording through the engine | `vn-audio-file` unit tests | Pass |
| Live source/sink over SPSC rings, underrun/drop counters | `vn-audio-file` unit tests | Pass |
| Live source/sink allocation guard | `crates/vn-audio-file/tests/no_alloc_live.rs` | Pass |
| Rate quality profiles and common ratios | `vn-audio-rate` unit tests | Pass against the stated thresholds |
| Rate report latency/tail/flush, 1:1 bypass, typed errors | `vn-audio-rate` unit tests | Pass |
| No codec/file/resampler in the engine or device crate | `cargo xtask audit` / dependency review | Pass |
| Device-level file+rate+device session | Not in this slice | Open composition work |

## 4. Limits and deferred work

- **Compressed codecs:** not in A4. `symphonia` remains the candidate, with its MPL-2.0 licence
  needing a deliberate decision; it is not a dependency now.
- **Sample corpus:** not committed. Tests use deterministic synthetic fixtures. A CC0/
  public-domain corpus with provenance and checksums can be added later as content tests, never
  as a loopback or latency instrument.
- **Device-level composition:** the adapter pieces exist, but no `vn-audio-io` session type
  owns a file source, a rate adapter and a device stream together. That composition and the
  declared-latency aggregation belong to the application/session layer.
- **Hardware:** no new device row, measured latency or bit-perfect claim is made. A3's open
  hardware evidence remains tracked in [`AUDIO-A3.md`](AUDIO-A3.md).
- **Floats:** non-finite samples are refused at decode/encode; integer inputs outside the
  format range clamp to full scale rather than wrapping.
- **WAV container coverage:** RIFF WAVE only; RF64, WAVE64, 24-in-32 containers, compressed
  chunks and non-PCM/non-float tags are refused as unsupported. The bounded header scan
  supports arbitrary pre-data chunks within the byte limit.

## 5. Next steps

1. Compose the three adapters in the application/session layer: file source → engine → rate
   adapter → device, with explicit rate selection and separate declared-latency aggregation.
2. Add a device-level live session test (with no hardware claim) that exercises the file
   source/sink rings alongside `vn-audio-io`'s output/duplex path.
3. Add compressed codec support only when a real content need appears, behind the existing
   bounded wrapper and after the licence review.
4. Add a provenance-checked CC0 corpus if content fixtures need real recordings.
5. Keep A3's hardware rows and 24-hour soak as the separate device-truth evidence; do not
   treat the A4 fixtures as a substitute.

## 6. Exit conditions

The A4 exit in [`AUDIO.md`](AUDIO.md) is met for the supported codec set: a same-rate lossless
fixture round trip is bit-exact; streamed decode and encode are bounded and partition-
invariant; malformed/oversized input has typed refusals; file playback and recording use the
same engine render path; the resampler has quality and latency reports with declared tail/flush
behaviour; the adapter reports its latency separately; and the engine crates have no codec,
file or resampler dependency.

The deliberately deferred items in section 4 are extensions, not hidden holes in the codec.
A3's hardware rows and soak remain open and are not solved by A4.
