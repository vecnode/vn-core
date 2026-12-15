# Audio A4 — file and rate adapters

**Status (2026-12-15).** Planned, not started. A4.0's decisions are proposed in section 3 and
must be confirmed before the first crate or dependency lands. This page is the contract for
that phase and the order in which it is earned. The engine contract is in
[`AUDIO.md`](AUDIO.md); the device layer and open hardware evidence are in
[`AUDIO-A3.md`](AUDIO-A3.md); the platform order is in
[`AUDIO-PLATFORM.md`](AUDIO-PLATFORM.md).

A1 gave the engine a deterministic offline driver, A2 gave it prepared graph plans and
compiled latency/tails, and A3 gave the device layer capture, full duplex, typed identity and a
bounded recording surface. A4 adds **content and conversion** around that engine: a bounded
file decoder and encoder, playback and recording through the same render path, and an explicit
sample-rate converter. It is a set of adapters, not a second engine or a second renderer.

The engine stays pure and single-rate. Codecs, file I/O and resampler dependencies belong to
adapter crates; `vn-audio` must not name a file, codec, resampler or device API.

## 1. Where A3 leaves the adapter boundary

- `vn-audio` owns planar `f64` blocks, the compiled graph, the absolute event schedule, the
  target rail, `GraphPlan` install/retirement and node latency/tail declarations. It has no
  file, codec, clock, device or resampler dependency.
- `Engine::render_offline` renders a chosen span through the same block path as a live stream.
  It allocates its one-time block scratch before rendering and is not a callback.
- `vn-audio-io` owns the cpal device layer: output, full-duplex `Duplex`, capture-only
  `Capture`, typed device selection, classified errors, control-side restart, a stable-key
  target table and the optional callback allocation guard.
- A3.5 hardware rows and the 24-hour soak remain open and are not solved or hidden by A4.
- Missing: a bounded decoder/encoder, a file playback/recording session, and an explicit
  sample-rate adapter with a quality and latency report.

## 2. Required contract

| Property | Rule |
| --- | --- |
| Bounded decode | A decoder reads a stated amount of input at a time and never allocates from an untrusted header size. Truncated, malformed, over-large and unsupported inputs return typed errors with the offending offset or value. |
| Bounded encode | An encoder writes bounded blocks and reports written bytes/frames. It never builds the whole file in memory. |
| Lossless round trip | For every supported same-rate PCM or floating-point format, encoding then decoding a fixture reproduces the sample values bit for bit (integer samples exactly; finite floating-point samples by their bit pattern where the format preserves it). |
| Streaming | Decode and encode advance in caller-chosen frame blocks. Changing the block size or partition does not change the result. Memory is bounded by the block and the codec metadata, not by the file length. |
| Playback and recording | File samples enter the same engine render path as live audio; recorded engine output leaves through the same path. A file session is not a second renderer and does not bypass the event, target or latency contracts. |
| Rate conversion | Conversion happens only at an explicit adapter edge with a stated quality profile, input/output rates, latency and tail/flush behaviour. The engine has one rate; no hidden resampling appears in `vn-audio` or the device adapter. |
| Adapter latency | An adapter reports its declared latency (in frames at a named rate) and its tail/flush length separately from the engine's declared node latency and the device's measured round trip. No adapter turns a buffer size or a filter length into a measured-latency claim. |
| Real-time boundary | A live feeder or sink allocates nothing, takes no lock, logs nothing and blocks nothing in the audio callback. File I/O happens on the control side or in an offline session, never on the audio thread. |
| Dependency and licence | Codec, file and resampler dependencies stay outside `vn-audio`. New audio crates are MIT and every candidate dependency passes a licence and real-time review before adoption. No `unsafe` in our sources. |
| Evidence | A same-rate lossless round-trip test, bounded-memory tests, a quality and latency report for resampling, adapter-latency tests and a dependency audit are part of the record. |

## 3. A4.0 decisions to confirm before code

| Decision | Proposed direction | Why it cannot be assumed |
| --- | --- | --- |
| Crate layout | Two MIT adapter crates: `vn-audio-file` for bounded content codecs and the playback/recording session, and `vn-audio-rate` for the explicit resampler. Names are provisional. `vn-audio` is unchanged and `vn-audio-io` stays the device crate. | Putting codecs or resamplers in `vn-audio` breaks the pure engine; putting them in the device crate forces every file consumer to link cpal. |
| First codec scope | Start with WAV (RIFF) PCM: 8/16/24/32-bit integer and 32/64-bit float, mono/stereo and explicit channel counts, with unsupported tags refused. Compressed formats are later opt-in adapters after a licence and quality review. | WAV gives a real lossless fixture and round trip without committing to a codec stack. Hound, symphonia and a small in-crate RIFF core are candidates to compare on licence, streaming bounds and maintenance. |
| File I/O boundary | Keep the codec core byte-slice in / byte-slice out and testable without a filesystem. Put file opening/reading/writing in an explicit file adapter type in the adapter crate (or a feature), never in the engine or the pure codec core. | A pure codec is easier to fuzz, test and reuse; an unexamined `std::fs` in the core would blur the layering. |
| Resampler | Evaluate `rubato` first; accept it only after licence, no-`unsafe` boundary, streaming-member and latency review. Otherwise choose another permissive, reviewed resampler or an explicit bounded windowed-sinc implementation. Expose named quality profiles, never an implicit default that changes rates. | Resampling quality and latency are observable product decisions, and hidden conversion breaks the engine's one-rate contract. |
| Resampler latency | Report filter latency at the input and output rates, the flush/tail length and the quality profile. A 1:1 rate session bypasses conversion unless an explicitly selected profile is requested. | A resampler's delay is not a device round trip and cannot be inferred from a block size. |
| Playback/recording session | Use `Engine::render_offline` for offline file-to-file work. For live work, feed a file source into the engine through a bounded preallocated input feed and record engine output through a bounded sink/ring, reusing the A3 capture/duplex pattern. | The existing offline driver is the reference renderer; a separate file renderer would risk a second semantic model. |
| Adapter latency contract | An adapter exposes a typed report with declared frames at its input/output rate, tail/flush and quality; a session/device owner aggregates declared adapter latency separately from node and measured-device latency. | The engine's node latency contract is for graph nodes; hiding edge adapters inside it would confuse declared and measured values. |
| Fixtures and content | Generate deterministic synthetic PCM fixtures in tests. A small CC0/public-domain sample corpus may be added later under `assets/audio/` with a provenance/licence README; samples are content tests, not a loopback instrument and not a latency claim. | Fixtures must be reproducible and redistributable; a sample file cannot measure a round trip. |
| Memory and error policy | State per-call limits (frames, channels, bytes, header claims) and check all arithmetic with typed overflow errors. Use caller-owned buffers or bounded internal blocks; never allocate from an untrusted size. | A file is untrusted input; a header can claim a size larger than the machine, and the engine must not panic or exhaust memory. |
| Dependency and licence review | New audio crates are MIT. `hound`, `symphonia` and `rubato` are candidates, not commitments; record the licence and real-time review in the changelog and `THIRD-PARTY-NOTICES.md` before adoption. | A codec or resampler dependency can carry a licence or allocation pattern the audio boundary cannot accept. |

## 4. Slices

### A4.1 — bounded codec core

Add the pure byte-level codec core for the first format set: validate headers, decode into
caller-owned planar `f64` blocks, encode from planar blocks, and report typed errors with the
offending offset. Enforce caps on frames, channels, block size and claimed byte length. Add a
lossless same-rate fixture round trip for every supported format and channel count.

**Tests.** Encode → decode bit-exact for each supported PCM/float format, mono and stereo;
decode → encode → decode stability; truncated header; bad chunk size; unsupported tag; invalid
block alignment; claimed size larger than the input; integer overflow; odd chunk padding; every
error is typed and no panic occurs. Block-size invariance: the same byte stream decoded with
different caller block sizes yields bit-identical samples.

**Exit.** A same-rate lossless fixture round-trip is bit-exact; malformed or oversized input
is refused with typed bounds; the codec core compiles without file I/O and the engine crates
gain no codec dependency.

### A4.2 — playback and recording through the engine

Add a file-source/sink session over the existing engine. Offline playback decodes into the
engine through `Engine::render_offline` (or an equivalent prepared-block loop); recording
captures engine output into the encoder without a second renderer. Add the live path only
through the existing bounded feed/sink pattern, with the control side owning file I/O.

**Tests.** File → engine → file for a known fixture matches a direct offline render; recording
a known engine signal encodes and decodes back to the reference; changing block partitions and
preparation sizes does not change the result; bounded memory is measured and asserted; live
feeder/sink allocation-guard coverage; source end, EOF, short reads and cancellation are
defined outcomes.

**Exit.** Playback and recording use the same engine render path; streamed decode/encode are
bounded in memory; a live feeder/sink allocates nothing on the audio thread; no second
renderer exists.

### A4.3 — explicit sample-rate adapter

Add the resampler crate behind named quality profiles. It must accept streaming blocks, report
its declared latency and tail/flush length, handle end-of-stream flush without discarding the
tail, and refuse invalid rates. A 1:1 session bypasses conversion unless explicitly requested.

**Tests.** Quality report (passband, stopband/alias rejection, THD or SNR as appropriate) for
each profile and common ratios (44.1 ↔ 48, 48 ↔ 96, 44.1 ↔ 96); latency and tail measured and
declared; no aliasing or discontinuity at block boundaries; flush drains the tail; 1:1 bypass is
bit-exact; invalid ratios refused; allocation and CPU budget recorded outside the correctness
gate.

**Exit.** Resampling has an independent quality and latency report; conversion is explicit at
one adapter edge; the engine remains single-rate and has no resampler dependency.

### A4.4 — adapter integration and evidence

Connect the file and resampler adapters to a session/device owner with declared latency
aggregation, add the lossless and bounded-memory acceptance tests, and record dependency
licences and real-time review. Update the conformance record, docs, changelog, README and
licence notices. Optional: add the provenance-checked CC0 sample corpus as content fixtures.

**Exit.** The A4 exit conditions in section 9 are evidenced; a downstream application can
decode, play, resample and record through the same engine without pulling a codec, file or
resampler dependency into `vn-audio`.

## 5. Test matrix

1. Same-rate lossless round trip is bit-exact for every supported format and channel count.
2. Decode/encode are block-partition invariant and bounded in memory.
3. Malformed, truncated, oversized, unsupported and over-limit inputs return typed errors.
4. File playback through the engine matches a direct offline render of the same samples.
5. Recording through the engine round-trips the engine output for the supported formats.
6. The live feeder/sink path allocates nothing on the audio thread.
7. Resampling quality: passband, stopband, alias rejection and distortion are measured per
   profile and ratio; the report is independent of the device.
8. Resampler latency, tail and flush are declared and tested; a 1:1 session bypasses conversion.
9. Adapter latency is kept separate from engine declared latency and measured device latency.
10. Dependency audit proves `vn-audio` has no codec, file or resampler dependency and the new
    audio crates remain MIT with reviewed dependencies.
11. A3.5 hardware rows and the 24-hour soak remain tracked separately; A4 does not turn a
    platform-neutral test into a device claim.

## 6. Implementation order and next steps

1. **Confirm A4.0.** Decide the crate layout, first codec scope, file-I/O boundary, resampler
   candidate and adapter-latency contract. Record the decisions in this page before the first
   public type changes.
2. **License and dependency review.** Compare `hound`, `symphonia` and a small in-crate RIFF
   core; compare `rubato` against the real-time boundary. Record why the selected dependency
   is acceptable or why a bounded in-crate core was chosen.
3. **Build A4.1.** Add the codec crate (MIT), workspace member, layout entry, fixtures and
   bounded/round-trip/error tests. Keep `vn-audio` unchanged.
4. **Build A4.2.** Add the file session over the existing engine and offline driver; add the
   bounded live feeder/sink path and the allocation guard.
5. **Build A4.3.** Add the explicit rate adapter with profiles, quality/latency report and
   flush/tail tests.
6. **Build A4.4.** Integrate declared adapter latency, update docs/conformance/licence notices
   and the changelog, and record the acceptance evidence. Only then close A4.

A4 does not change A3's hardware evidence; those rows stay tracked in
[`AUDIO-A3.md`](AUDIO-A3.md).

## 7. Risks and limits

| Risk | Why it matters | Mitigation |
| --- | --- | --- |
| A codec or resampler says "streaming" but buffers the file. | Memory then grows with content and a long file can exhaust the process. | State per-call caps, measure peak memory in tests and keep the network/file path byte-slice bounded. |
| A header claims an enormous size. | Parsing must not allocate or panic from untrusted input. | Check arithmetic, cap frames/channels/bytes and return typed errors. |
| Hidden resampling. | Quality and latency become unreportable and the engine's one-rate contract is false. | Conversion only at an explicit adapter; default exact rate; 1:1 bypass tested. |
| A resampler's tail is dropped at end of stream. | The last samples disappear and the measured latency is wrong. | Declare tail/flush; test end-of-stream flush and boundary continuity. |
| A sample corpus is mistaken for a loopback instrument. | Content fixtures do not measure device latency. | Keep samples in A4 content tests; measured device latency remains the A3.5 hardware row. |
| Codec licence leaks into the MIT audio crates. | The audio boundary is deliberately permissive. | Review licences before adoption; record them in the notices; keep dependencies in adapter crates. |
| Real-time work sneaks into the file session. | File I/O in a callback is the wrong failure mode. | Control-side buffers and an allocation-guard test for the live feeder/sink boundary. |

## 8. Out of scope for A4

- MIDI, transport, tempo mapping, automation lanes and plugin hosts (A5).
- Exclusive-mode, ASIO, PipeWire/JACK, dither, true peak and backend quality (A6).
- A DAW, arrangement view, synth or sampler product.
- A broad codec catalogue: compressed formats are separate opt-in adapters with their own
  licence and quality review, not a prerequisite for the first lossless round trip.
- Bit-perfect, hardware support or measured-latency claims beyond the recorded A3 device rows.
- Network audio, streaming services and telemetry.

## 9. Exit

A4 is complete when a same-rate lossless fixture round-trip is bit-exact; streamed decode and
encode are bounded in memory and partition-invariant; malformed/oversized input has typed
refusals; file playback and recording use the same engine and render path; a resampler has an
independent quality and latency report with declared tail/flush behaviour; an adapter reports
its latency into the engine/session contract without confusing it with engine node latency or
measured device latency; and the engine crates have no codec, file or resampler dependency.
