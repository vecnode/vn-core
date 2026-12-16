# Dependencies

The suite is four desktop applications that people run on their own machines; every crate
that enters the graph is compiled by them, shipped to them, and audited by somebody. The
policy is therefore conservative and written down.

## The numbers at 0.3.4

| Measure | Value |
| --- | --- |
| Dependencies of `vn-core` | **0** |
| Direct third-party dependencies in the workspace | **13** (`serde`, `serde_json`, `log`, `fs4`, `sha2`, `command-group`, `zip`, `miniz_oxide`, `object`, `ureq`, `egui`, `eframe`, `sysinfo`) |
| Direct dependency declarations across the twelve crates and the application | 40 |
| Packages in `Cargo.lock`, all platforms and dev-dependencies included | 451 |
| Declared dependencies whose source never names them | **0** — `cargo xtask audit` fails otherwise |
| Release binary (`vn-core-demo`, Windows x86_64) | 13.7 MB, measured at 0.1.0 |

`vn-core` is the vocabulary every application imports, so it has no dependencies at all: a
`serde` or a JSON crate there would be inherited by every product for one helper.

The archive reader moved the lockfile from 442 to 445 packages. Three packages — `zip`,
`zlib-rs` and `typed-path` — while `flate2` and `crc32fast` were already in the graph:
`zip` with its default features off pulls only the deflate reader and its pure-Rust
backend, so the graph gains a reader, not a compression suite.

`vn-pdf` needs `miniz_oxide`, which was already in the lock through another crate's PNG
support, so the PDF crate adds **no package at all** — only its own entry (445 → 446).
`vn-docker` needs `serde_json`, already the workspace's parser, so it adds no package
either (446 → 447 is the crate's own entry).

`vn-signature` needs only `vn-core`, which is in the workspace, so it adds its own entry and
nothing else. `vn-binary` needs `object`, the maintained reader for PE, ELF and Mach-O, and that
is the one dependency wave three bought: it arrives with default features off, so it reads
headers and does not pull in the compressed-debug-section decoders the suite never opens
(447 → 450 is `vn-signature`, `object` and `vn-binary`). `vn-graph` needs only `vn-core`, so it
adds its own entry and no package (450 → 451).

The audio foundation in 0.4.6 adds `cpal` and `rtrb` to the lockfile, plus the test-only
`assert_no_alloc` used by both audio crates. They are the first dependencies that require a
system development package on Linux (ALSA); that cost is deliberate and named in
[`AUDIO.md`](AUDIO.md). The example screens are opt-in, so an application that disables the
`audio` feature does not compile them.

## What was removed, and why

| Removed | Was used for | Replaced by |
| --- | --- | --- |
| `serde`, `serde_json` in `vn-core` | nothing | — |
| `vn-core` in `vn-ui` | nothing | — |
| `log` in `vn-net` and `vn-shell` | nothing | — |
| `env_logger` | level filter and formatting | `log`'s `Log` trait implemented in `vn-platform::log` (about 80 lines) |
| `directories` | `ProjectDirs` / `BaseDirs` | the platform rules in `vn-platform::paths`, written with `std::env` |

The two replacements are the point of the exercise: they were small, their behaviour was
already documented as *this suite's policy*, and their transitive trees (`anstream`,
`anstyle`, `is_terminal`, `dirs-sys`, …) were larger than the code they replaced. The
release binary fell from 14.8 MB to 13.7 MB and the build lost two crates to compile.

## What stays, and why it must

These are not "rough pure Rust solution" candidates. Each one either needs the operating
system in a way the standard library does not expose, or is cryptography:

| Crate | Why it stays | What replacing it would mean |
| --- | --- | --- |
| `egui`, `eframe` | The window, the renderer, the event loop, accessibility, IME. | Writing a GUI stack. This repository is the *application* foundation, not a toolkit. |
| `serde`, `serde_json` | Every settings file, the GitHub and Ollama responses, the cache. | A hand-written JSON parser: a security surface with no upside, and a second definition of the file format. |
| `log` | The facade the libraries log through. | A global logger with no facade couples every crate to one implementation. `log` is a few hundred lines with no dependencies. |
| `fs4` | An advisory file lock released by the operating system when the process dies. | `flock`/`LockFileEx` through FFI — `unsafe`, which this workspace forbids, and the exact kind of code a wrapper exists to get right. |
| `command-group` | A child that owns a process group (a job object on Windows), so a cancel kills the tree. | `setpgid`/`CreateJobObject` through FFI — `unsafe`, and easy to get subtly wrong. |
| `sha2` | SHA-256. | A hand-written hash. Never. `sha2` is RustCrypto, pure Rust, and audited by people who do this for a living. |
| `ureq`, `rustls`, `ring`, `rustls-platform-verifier` | HTTPS with the operating system's certificate store. | A hand-written TLS stack, or a bundled root store with a licence this suite does not accept. Both are worse than the dependency. |
| `sysinfo` | One snapshot of OS, memory, cores and uptime. | Per-platform `/proc`, `sysctl`, `GlobalMemoryStatusEx` calls: FFI, `unsafe`, and four implementations to get wrong. `sysinfo` is pure Rust and lives in its own crate so only an application that asks for it compiles it. |
| `zip`, `flate2`, `zlib-rs` | Reading the archive the suite's own releases are, with every path and budget checked. | A hand-written zip reader: a security surface where zip64, data descriptors and a lying header each get their own bug, and a second refusal list to review. The `zip` crate is MIT, and its default features are off: `deflate` is the only method the suite reads and `aes`, `bzip2`, `lzma` and `zstd` stay uncompiled. |
| `miniz_oxide` | Inflating a PDF `FlateDecode` stream, through the **bounded** API. | A hand-written inflater, or a C zlib. `miniz_oxide` is pure Rust (MIT / Zlib / Apache-2.0), already in the graph, and its `decompress_to_vec_*_with_limit` is the function that closes the decompression-bomb defect the shared reader inherited. |
| `cpal` | One output stream on WASAPI, CoreAudio and ALSA, with device enumeration and event callbacks. Its FFI is the `unsafe` the audio path needs; our crates remain `unsafe`-free. | Three backends and their hand-written FFI is exactly the wheel this project should not invent. It lives in its own crate so only an application with the audio feature compiles it. |
| `rtrb` | The wait-free SPSC queue from a control thread to the callback. | A hand-written lock-free ring buffer with its own memory-ordering proof. The queue is not the interesting product. |
| `rustfft` | Fixed-window spectrum calculation in `vn-audio-analysis`, outside the engine and only on the control side. | A hand-written FFT plan and its twiddle/algorithm variants; the analyzer still owns the bounded window, normalization and allocation contract. The crate is MIT OR Apache-2.0 and adds no dependency to `vn-audio`, `vn-audio-io` or `vn-audio-file`. |
| `assert_no_alloc` | Test-only guard that makes the render path fail if it calls the allocator. | A test harness, not a release dependency; a hand-written guard would need a global allocator and `unsafe` in our own test code. |
| `tempfile` | Test-only temporary directories. | Not in any release binary. |

## Rules for adding one

1. **Two consumers.** A dependency added for one application belongs in that application.
2. **The licence allow-list.** `deny.toml` is the set of licences this workspace accepts;
   a crate outside it is a deliberate decision recorded in the pull request.
3. **No `unsafe` in our code.** A crate that needs `unsafe` must wrap it behind a safe
   interface narrow enough to review, and be named in `THIRD-PARTY-NOTICES.md`.
4. **No C toolchain** in the default build, unless there is no pure-Rust option and the
   reason is written down.
5. **It must be named by the source.** `cargo xtask audit` fails on a declared dependency
   that no source file mentions.
6. **It must compile on Windows, Linux and macOS** without a platform runner, because the
   gate is one job with cross-platform type-checking.

The survey of what the downstream applications need, and which of those should become
modules here, is in [`MODULES.md`](MODULES.md).
