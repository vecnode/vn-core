# Audio A4 — file and rate adapters

**Status (2026-12-15).** A4.0 decisions are confirmed and A4.1–A4.4 are delivered on the
development line after the 0.4.8 release. `vn-audio-file` carries the bounded WAV codec and
the playback/recording adapters; `vn-audio-rate` carries the explicit `rubato` sample-rate
adapter. The pure engine and device crates gain no codec, file or resampler dependency.

The first codec scope is deliberately limited to what the selected `hound` codec exposes: WAV
PCM 8/16/24/32-bit and IEEE 32-bit float. A 64-bit float WAV is refused with a typed error
rather than decoded through a second codec path. Compressed formats, a sample corpus and a
device-level file+rate+device session remain later work; no hardware, bit-perfect or
measured-latency claim is made here.

The engine contract is in [`AUDIO.md`](AUDIO.md); the device layer and open hardware evidence
are in [`AUDIO-A3.md`](AUDIO-A3.md); the platform order is in
[`AUDIO-PLATFORM.md`](AUDIO-PLATFORM.md).

## 1. A4.0 decisions (confirmed)

| Decision | Result |
| --- | --- |
| Crate layout | Two new MIT crates: `vn-audio-file` for bounded codecs and playback/recording adapters, `vn-audio-rate` for the explicit resampler. `vn-audio` is unchanged and `vn-audio-io` stays the device crate. |
| First codec scope | WAV PCM 8/16/24/32-bit and float 32, mono/multi-channel, including the WAVE_FORMAT_EXTENSIBLE headers `hound` writes for wider layouts. Unsupported and compressed tags are refused. |
| File-I/O boundary | The byte-slice codec core is always present. Filesystem access is an explicit `file` feature default; `--no-default-features` is the pure codec build. Live ring adapters are the `live` feature, also default. |
| WAV implementation | `hound` 3.5.1 (Apache-2.0), wrapped by our limits, streaming blocks, typed errors and clamp/non-finite rules. `hound` does not expose float 64, so that format is refused. A future codec extension replaces the wrapper, not the engine. |
| Resampler candidate | `rubato` 5.1.1 (MIT OR Apache-2.0) with `default-features = false`: the async sinc/poly profiles are used; the FFT feature is not pulled in. A future extension can replace the adapter behind the same report. |
| Adapter-latency contract | A separate typed [`RateReport`](../crates/vn-audio-rate/src/lib.rs) carries latency at the output rate, tail input frames, flush chunks, flush output max and quality profile. It is not engine node latency and not a device measurement. |
| Composition boundary | The application or session owner composes file → engine → rate adapter → device. The file and rate crates do not depend on cpal; the device crate does not pull in codecs, files or a resampler. |
| Fixtures and corpus | Deterministic synthetic PCM fixtures in tests. No sample corpus is committed in this slice. |
| Safety policy | Caller-overridable `Limits`; checked arithmetic; typed errors with offsets/fields; no allocation from untrusted header sizes; non-finite samples refused; integer encoding clamps to full scale. |
| Licence decision | New audio crates are MIT; `hound` is Apache-2.0 and `rubato` is MIT OR Apache-2.0. `symphonia` (MPL-2.0) stays deferred and is not a dependency. |

The licence facts were reviewed against the crates: `rubato` is MIT OR Apache-2.0, `hound` is
Apache-2.0 and `symphonia` is MPL-2.0. `symphonia` was not adopted for the first lossless WAV
slice.

## 2. Delivered slices

### A4.1 — bounded WAV codec core

`vn-audio-file` exposes the streaming `WavDecoder<R: Read>` and `WavEncoder<W: Write + Seek>`
along with:

- `AudioSpec { sample_rate, channels, format }` and `SampleFormat::{Pcm8, Pcm16, Pcm24,
  Pcm32, Float32}`;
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

Tests in `crates/vn-audio-file/src/wav.rs` cover:

- encode → decode bit-exact at the same rate for all five supported formats and channel
  counts 1, 2 and 3 (with integer fixtures taken from their exact normalized values);
- decode partition invariance with block sizes 1, 2, 5, 16, the whole file and one past the
  end;
- malformed header, truncated data and an error on a partial frame;
- per-call, channel and buffer limits;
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

- `Cargo.lock` records `hound`, `rubato` and their resolved dependencies; the new crates are
  workspace members and MIT.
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
| Same-rate lossless round trip, all supported formats/channels | `vn-audio-file` unit tests | Pass |
| Partition-invariant streaming decode | `vn-audio-file` unit tests | Pass |
| Malformed/truncated/oversized/unsupported refusals | `vn-audio-file` unit tests | Pass (first format set; float 64 refused as unsupported) |
| Playback through the engine, recording through the engine | `vn-audio-file` unit tests | Pass |
| Live source/sink over SPSC rings, underrun/drop counters | `vn-audio-file` unit tests | Pass |
| Live source/sink allocation guard | `crates/vn-audio-file/tests/no_alloc_live.rs` | Pass |
| Rate quality profiles and common ratios | `vn-audio-rate` unit tests | Pass against the stated thresholds |
| Rate report latency/tail/flush, 1:1 bypass, typed errors | `vn-audio-rate` unit tests | Pass |
| No codec/file/resampler in the engine or device crate | `cargo xtask audit` / dependency review | Pass |
| Device-level file+rate+device session | Not in this slice | Open composition work |

## 4. Limits and deferred work

- **64-bit float WAV:** refused because `hound` 3.5.1 does not expose a float-64 path. A future
  codec adapter can add it behind the same `WavDecoder`/`WavEncoder` contract when needed.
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

## 5. Next steps

1. Compose the three adapters in the application/session layer: file source → engine → rate
   adapter → device, with explicit rate selection and separate declared-latency aggregation.
2. Add a device-level live session test (with no hardware claim) that exercises the file
   source/sink rings alongside `vn-audio-io`'s output/duplex path.
3. Add float-64 or compressed codec support only when a real content need appears, behind the
   existing bounded wrapper and after the licence review.
4. Add a provenance-checked CC0 corpus if content fixtures need real recordings.
5. Keep A3's hardware rows and 24-hour soak as the separate device-truth evidence; do not
   treat the A4 fixtures as a substitute.

## 6. Exit conditions

The A4 exit in [`AUDIO.md`](AUDIO.md) is met for the approved first codec set: a same-rate
lossless fixture round trip is bit-exact; streamed decode and encode are bounded and
partition-invariant; malformed/oversized input has typed refusals; file playback and recording
use the same engine render path; the resampler has quality and latency reports with declared
tail/flush behaviour; the adapter reports its latency separately; and the engine crates have no
codec, file or resampler dependency.

The deliberately deferred items in section 4 are extensions, not hidden holes in the first
slice. A3's hardware rows and soak remain open and are not solved by A4.
