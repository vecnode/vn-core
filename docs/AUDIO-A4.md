# Audio A4 — file and rate adapters

**Status (2026-12-15).** A4.0 decisions are confirmed and A4.1–A4.4 are delivered in 0.4.9.
On the development line after 0.4.9, A4.5 adds optional lossless FLAC and A4.6 adds the
file+rate+device session and declared-latency aggregation. `vn-audio-file` carries the bounded
WAV and FLAC codecs and the playback/recording adapters; `vn-audio-rate` carries the explicit
`rubato` sample-rate adapter; `vn-audio-session` composes them. The pure engine and device
crates gain no codec, file or resampler dependency.

The first WAV codec set is PCM 8/16/24/32-bit and IEEE float 32/64-bit. The container and the
sample conversion are implemented in-crate in safe Rust; `hound` was evaluated for the initial
PCM/float-32 path, but it does not expose 64-bit float, so the codec was replaced with our own
bounded RIFF/WAVE implementation rather than leaving a format hole. FLAC is an optional
`flac` feature through `flac-codec` for integer PCM 8/16/24/32-bit. A sample corpus remains
later work; no hardware, bit-perfect or measured-latency claim is made here.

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

**Composition.** This slice provides the adapters; A4.6 adds the control-side
`vn-audio-session` that composes them for file-to-device playback. The device crate itself
still does not depend on a codec, file adapter or resampler.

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

### A4.5 — optional lossless FLAC

The `flac` feature on `vn-audio-file` is off by default and adds `flac-codec` (MIT/Apache-2.0,
`#![forbid(unsafe_code)]`, no unsafe in our adapter). `crate::flac` adds:

- `FlacDecoder<R: Read>` and `FlacEncoder<W: Write + Seek>` for integer PCM 8/16/24/32-bit;
  FLAC float, 4–32-bit depths outside that set and more than eight channels are refused;
- streaming decode/encode with bounded per-block work; the decoder normalizes signed integer
  samples to planar `f64`, the encoder rounds and clamps integer input;
- optional `FileFlacDecoder` / `FileFlacEncoder` behind `file`, with the same pre-decode byte
  limit as WAV;
- `AudioDecoder` / `AudioEncoder` traits shared with the WAV adapter, so a session can select
  either codec without branching on the container.

Tests cover all four supported depths at 1/2/3 channels, malformed FLAC, float/channel/spec
refusals, WAV/FLAC parity through the player contract, and an external `ffprobe` observation
(`flac`, 48 kHz, 1 channel) of the example output.

### A4.6 — device session and latency aggregation

`vn-audio-session` (MIT) is control-side composition, not a device crate. `FileFeeder<D>` owns
a bounded decoder → optional `RateAdapter` → `FileSourceHandle` path and pumps blocks without
running file I/O or resampling in the audio callback. The direct path requires matching rates;
a rate profile is required for a rate mismatch, and an explicit profile is also honoured at
equal rates. The rate path requires a known total frame count, skips declared adapter latency,
bounds playback to the duration target and flushes the tail.

`PlaybackSession<D>` builds the pass-through engine, opens a `vn-audio-io` output stream and
exposes `pump`, `is_done`, `handle` and `info`; the engine callback sees only the bounded
`FileSource` ring. `SessionLatency` keeps `engine_latency_frames`, the optional `RateReport`
and the optional measured `LatencyReport` in separate fields. Declared engine-rate totals are
only formed when the rate adapter's output rate is the engine rate; no device round trip is
ever folded into a declared number.

Tests exercise a direct WAV feeder through an offline engine, a 44.1 → 48 kHz high-profile
feeder with a bounded output target, rate-required/size refusals, and the separation of
declared and measured latency. No hardware device is opened in the tests; the device path is
compiled but carries no hardware claim.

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
| FLAC integer PCM round trip, depths and channels | `vn-audio-file --features flac` unit tests | Pass, 8/16/24/32-bit, 1/2/3 channels |
| FLAC external container read | `cargo run -p vn-audio-file --features flac --example flac_roundtrip -- target/flac.flac`, then `ffprobe` | `flac`, 48 kHz, 1 ch; exact in-adapter readback |
| WAV/FLAC player-contract parity | `vn-audio-file` unit tests | Pass |
| Direct and rate-converting file feeding | `vn-audio-session` unit tests | Pass (offline engine, no device opened) |
| Declared engine/adapter latency vs measured device latency | `vn-audio-session` unit tests | Pass, kept separate |
| No codec/file/resampler in the engine or device crate | `cargo xtask audit` / dependency review | Pass |

## 4. Limits and deferred work

- **Other compressed codecs:** FLAC is delivered behind the optional `flac` feature.
  `symphonia` remains the candidate for other formats (MP3/AAC/Ogg Vorbis), with its MPL-2.0
  licence needing a deliberate decision; it is not a dependency now.
- **Sample corpus:** not committed. Tests use deterministic synthetic fixtures. A CC0/
  public-domain corpus with provenance and checksums can be added later as content tests, never
  as a loopback or latency instrument.
- **Device session evidence:** `vn-audio-session` composes the adapters and opens the device
  path, but no automated test opens a real audio device. The session's device path therefore
  carries no hardware or measured-latency claim; A3's rows remain the device evidence.
- **Hardware:** no new device row, measured latency or bit-perfect claim is made. A3's open
  hardware evidence remains tracked in [`AUDIO-A3.md`](AUDIO-A3.md).
- **Floats:** non-finite samples are refused at decode/encode; integer inputs outside the
  format range clamp to full scale rather than wrapping.
- **WAV container coverage:** RIFF WAVE only; RF64, WAVE64, 24-in-32 containers, compressed
  chunks and non-PCM/non-float tags are refused as unsupported. The bounded header scan
  supports arbitrary pre-data chunks within the byte limit.

## 5. Next steps

1. Add a device-level session test with no hardware claim that exercises the file source and
   rate adapter alongside `vn-audio-io`'s output/duplex path; keep the real hardware rows with
   A3.
2. Add another compressed format only when a real content need appears, behind the existing
   bounded wrapper and after the licence review.
3. Add a provenance-checked CC0 corpus if content fixtures need real recordings.
4. Keep A3's hardware rows and 24-hour soak as the separate device-truth evidence; do not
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
