# Third-party notices

`vn-core` is licensed under MIT OR Apache-2.0, at your option. It uses the following
third-party work.
The full transitive set is pinned in `Cargo.lock`, and `deny.toml` is the licence allow-list a
`cargo deny check` would apply (the tool is not required to build or run the suite). The
authoritative generated list is [`docs/THIRD-PARTY-NOTICES.md`](docs/THIRD-PARTY-NOTICES.md).

`vn-core` itself has **no dependencies**: the logger, the folder policy and the format
helpers that would otherwise be third-party crates are implemented in `vn-platform` on the
standard library, so an application that only needs the vocabulary inherits nothing.

## Rust crates

| Crate | Licence | Used for |
| --- | --- | --- |
| `egui` | MIT OR Apache-2.0 | the immediate-mode interface |
| `eframe` | MIT OR Apache-2.0 | the window and event loop |
| `winit` (transitive) | MIT OR Apache-2.0 | the platform window |
| `wgpu` (transitive) | MIT OR Apache-2.0 | the GPU renderer |
| `naga` (transitive) | MIT OR Apache-2.0 | shader translation for wgpu |
| `serde` | MIT OR Apache-2.0 | serialisation |
| `serde_json` | MIT OR Apache-2.0 | the JSON files (preferences, cache) |
| `log` | MIT OR Apache-2.0 | the logging facade |
| `fs4` | MIT OR Apache-2.0 | the advisory file lock |
| `sha2` | MIT OR Apache-2.0 | SHA-256 |
| `object` | Apache-2.0 OR MIT | reading PE, ELF and Mach-O headers (`vn-binary`) |
| `command-group` | MIT OR Apache-2.0 | process groups / job objects |
| `sysinfo` | MIT | the machine snapshot in `vn-sys` |
| `ureq` | MIT OR Apache-2.0 | the optional HTTP client |
| `rustls` (transitive) | Apache-2.0 OR ISC OR MIT | TLS for `ureq` |
| `ring` (transitive) | ISC-style | the cryptography behind rustls |
| `rustls-platform-verifier` (transitive) | MIT OR Apache-2.0 | the operating system's certificate store |
| `cpal` | Apache-2.0 | WASAPI/CoreAudio/ALSA output streams for the audio layer |
| `rtrb` | MIT OR Apache-2.0 | the lock-free control queue into the audio callback and the output tap |
| `rubato` | MIT OR Apache-2.0 | explicit sample-rate conversion in `vn-audio-rate` |
| `flac-codec` | MIT OR Apache-2.0 | optional lossless FLAC integer-PCM codec in `vn-audio-file` |
| `rustfft` | MIT OR Apache-2.0 | fixed-window control-side spectrum calculation in `vn-audio-analysis` |
| `assert_no_alloc` (tests only) | BSD-1-Clause | fails a test if the audio render path allocates |

## Typefaces

| File | Licence |
| --- | --- |
| `assets/fonts/Inter-Regular.ttf` | SIL Open Font License 1.1 |
| `assets/fonts/Inter-SemiBold.ttf` | SIL Open Font License 1.1 |
| `assets/fonts/JetBrainsMono-Regular.ttf` | SIL Open Font License 1.1 |
| `crates/vn-installer-ui/assets/fonts/SchibstedGrotesk-Variable.ttf` | SIL Open Font License 1.1 |

The licence texts are `assets/fonts/LICENSE-Inter.txt` and
`assets/fonts/LICENSE-JetBrainsMono.txt`, with
`crates/vn-installer-ui/assets/fonts/LICENSE-SchibstedGrotesk.txt` beside the installer
interface typeface.

## Artwork

The suite crystal is drawn from the geometry in `crates/vn-ui/src/brand.rs`; there is no
third-party image in this repository.
